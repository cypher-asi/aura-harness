### The aura.ai website, in repos/aura-website

##### Added

- A new project, `repos/aura-website`: the aura.ai website, a React and
  TypeScript page built with Vite and a zustand store, in the Aura app's
  graphite colors. A bordered banner with "AURA" in block letters sits on
  top; under it the menu (HOME, FAQ, FEATURES, PRICING, PHILOSOPHY, and a
  DOCS tab), the chosen section and the links. The columns stack on small
  screens. Pricing, the FAQ and part of PHILOSOPHY are marked DRAFT.
- The merge queue checks a change there with npm (`npm ci`, typecheck,
  lint and build, or its tests), and skips it with a note on a machine
  without npm. CI runs the same in `.github/workflows/website.yml`, and
  CODEOWNERS names the folder.
