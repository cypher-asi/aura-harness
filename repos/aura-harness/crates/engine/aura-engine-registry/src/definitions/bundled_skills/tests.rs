//! The built-in skills: the compiled table matches the `skills/` folder,
//! every skill parses and its references exist, each 3D definition's
//! skills are built in, the index stays small, and writing them out to a
//! data directory makes them loadable on demand, references included.

use super::super::{AgentDefinition, AgentDefinitions, SkillsIn, SEED_DEFINITIONS};
use super::*;
use aura_context_skills::loader::SkillLoaderConfig;
use aura_context_skills::{SkillLoader, SkillManager};

const SPECIALISTS: [&str; 5] = ["3d-artist", "tech-artist", "rigger", "unreal-dev", "render"];

/// Characters per token, as the context breakdown estimates them.
const CHARS_PER_TOKEN: usize = aura_config::CHARS_PER_TOKEN;

fn crate_skills_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("skills")
}

fn files_on_disk(dir: &Path, root: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_on_disk(&path, root, out);
        } else {
            let relative = path.strip_prefix(root).unwrap();
            out.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn seed(name: &str) -> AgentDefinition {
    let (_, text) = SEED_DEFINITIONS
        .iter()
        .find(|(seed, _)| *seed == name)
        .unwrap_or_else(|| panic!("{name} is a seed"));
    AgentDefinition::parse(text, Path::new("seed.md")).unwrap()
}

/// A skill manager reading only the skills written to `data_dir`.
fn bundled_manager(data_dir: &Path) -> SkillManager {
    let dir = write_bundled_skills(data_dir).unwrap();
    SkillManager::new(SkillLoader::new(SkillLoaderConfig {
        bundled_dir: Some(dir),
        ..SkillLoaderConfig::default()
    }))
}

#[test]
fn the_table_holds_every_file_of_the_skills_folder() {
    let root = crate_skills_dir();
    let mut on_disk = Vec::new();
    files_on_disk(&root, &root, &mut on_disk);
    on_disk.sort();
    let mut table: Vec<String> = bundled_skill_files()
        .iter()
        .map(|(path, _)| (*path).to_string())
        .collect();
    table.sort();
    assert_eq!(
        table, on_disk,
        "run scripts/gen_bundled_skills.py after changing skills/"
    );
}

#[test]
fn every_built_in_skill_parses_and_its_references_exist() {
    let files: Vec<&str> = bundled_skill_files()
        .iter()
        .map(|(path, _)| *path)
        .collect();
    for name in bundled_skill_names() {
        let path = format!("{name}/SKILL.md");
        let (_, text) = bundled_skill_files()
            .iter()
            .find(|(file, _)| *file == path)
            .unwrap_or_else(|| panic!("{name} has a SKILL.md"));
        let (front, body) = aura_context_skills::parser::parse_skill_md(text)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(front.name, name);
        assert!(
            front.description.len() > 40,
            "{name}: describe when to load it"
        );
        assert!(
            text.len() < 3_000,
            "{name}: {} chars, keep it short",
            text.len()
        );
        assert!(
            body.contains("4.2") || body.contains("5.4"),
            "{name} names its version"
        );
        for word in body.split_whitespace() {
            let reference = word.trim_matches(|c: char| "`(),.:".contains(c));
            if let Some(file) = reference.strip_prefix("references/") {
                let full = format!("{name}/references/{file}");
                assert!(
                    files.contains(&full.as_str()),
                    "{name} refers to a missing {full}"
                );
            }
        }
    }
}

#[test]
fn each_specialists_skills_are_built_in() {
    let built_in = bundled_skill_names();
    for name in SPECIALISTS {
        let def = seed(name);
        assert!(!def.skills.is_empty(), "{name} has skills");
        for skill in &def.skills {
            assert!(
                built_in.contains(&skill.as_str()),
                "{name}: {skill} isn't built in"
            );
        }
        assert!(def.description.len() < 450, "{name}: a short description");
    }
}

#[test]
fn a_specialists_skill_index_stays_small_and_loads_each_skill_on_demand() {
    let dir = tempfile::tempdir().unwrap();
    let skills = bundled_manager(dir.path());
    for name in SPECIALISTS {
        let def = seed(name);
        assert!(def.has_skills(&skills), "{name}");
        let mut index = String::new();
        def.extend_system_prompt_with(&mut index, &skills, SkillsIn::Index);
        let mut full = String::new();
        def.extend_system_prompt_with(&mut full, &skills, SkillsIn::Full);
        let (index_tokens, full_tokens) =
            (index.len() / CHARS_PER_TOKEN, full.len() / CHARS_PER_TOKEN);
        println!("{name}: {index_tokens} tokens with its skill index, {full_tokens} with every skill in full");
        assert!(index_tokens < 1_600, "{name}: {index_tokens} tokens");
        assert!(
            index_tokens * 2 < full_tokens,
            "{name}: the index saves most of it"
        );
        for skill in &def.skills {
            assert!(
                index.contains(&format!("name=\"{skill}\"")),
                "{name}: {skill} indexed"
            );
            let loaded = def.load_skill(&skills, skill, None).unwrap();
            assert!(loaded.len() > 500, "{name}: {skill} in full");
        }
    }
}

#[test]
fn a_skills_reference_script_loads_by_its_path() {
    let dir = tempfile::tempdir().unwrap();
    let skills = bundled_manager(dir.path());
    let artist = seed("3d-artist");
    let script = artist
        .load_skill(
            &skills,
            "scene-validation",
            Some("references/validate_scene.py"),
        )
        .unwrap();
    assert!(script.contains("def check_object"), "{script}");
    let unreal = seed("unreal-dev");
    let untested = unreal
        .load_skill(
            &skills,
            "ue-python-editor",
            Some("references/list_assets.py"),
        )
        .unwrap();
    assert!(untested.contains("UNTESTED HERE"));
}

#[test]
fn writing_the_skills_keeps_them_current_and_drops_retired_ones() {
    let dir = tempfile::tempdir().unwrap();
    let root = write_bundled_skills(dir.path()).unwrap();
    let skill = root.join("asset-naming/SKILL.md");
    fs::write(&skill, "edited").unwrap();
    fs::create_dir_all(root.join("old-skill")).unwrap();
    fs::write(root.join("old-skill/SKILL.md"), "gone").unwrap();
    // A reference a later build renamed, in a skill it keeps.
    let stray = root.join("scene-validation/references/old_check.py");
    fs::write(&stray, "print('old')").unwrap();
    fs::write(root.join("stray.txt"), "not a skill").unwrap();
    write_bundled_skills(dir.path()).unwrap();
    assert!(!stray.exists(), "a dropped reference is removed");
    assert!(!root.join("stray.txt").exists());
    assert!(root
        .join("scene-validation/references/validate_scene.py")
        .exists());
    assert!(
        fs::read_to_string(&skill)
            .unwrap()
            .contains("name: asset-naming"),
        "rewritten"
    );
    assert!(!root.join("old-skill").exists(), "retired");
    let before = fs::metadata(&skill).unwrap().modified().unwrap();
    write_bundled_skills(dir.path()).unwrap();
    assert_eq!(
        fs::metadata(&skill).unwrap().modified().unwrap(),
        before,
        "left alone"
    );
}

#[test]
fn a_users_skill_of_the_same_name_wins_over_the_built_in_one() {
    let dir = tempfile::tempdir().unwrap();
    let personal = dir.path().join("personal");
    fs::create_dir_all(personal.join("asset-naming")).unwrap();
    fs::write(
        personal.join("asset-naming/SKILL.md"),
        "---\nname: asset-naming\ndescription: Our studio's names.\n---\nUse our names.\n",
    )
    .unwrap();
    let skills = SkillManager::new(SkillLoader::new(SkillLoaderConfig {
        personal_dir: Some(personal),
        bundled_dir: Some(write_bundled_skills(dir.path()).unwrap()),
        ..SkillLoaderConfig::default()
    }));
    let loaded = seed("unreal-dev")
        .load_skill(&skills, "asset-naming", None)
        .unwrap();
    assert!(loaded.contains("Use our names."), "{loaded}");
}

#[test]
fn the_specialists_are_seeded_into_a_new_roster() {
    let dir = tempfile::tempdir().unwrap();
    let defs = AgentDefinitions::load_or_seed(dir.path()).unwrap();
    for name in SPECIALISTS {
        assert!(defs.get(name).is_some(), "{name} seeded");
    }
}
