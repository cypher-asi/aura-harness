#!/bin/bash
# distribute.sh: the iPhone app for a real phone (docs/ios-device-testing.md).
#
# Usage: distribute.sh testflight     sign the Release app and upload it to TestFlight
#        distribute.sh unsigned-ipa   an unsigned Release .ipa, for a sideloading tool to sign
#        distribute.sh check          check testflight's settings only (runs anywhere)
#
# `testflight` and `check` read these from the environment (in CI, the
# repository's Actions secrets and variables):
#
#   APPLE_TEAM_ID                 the Apple Developer team id (10 characters)
#   APP_STORE_CONNECT_KEY_ID      the App Store Connect API key's id
#   APP_STORE_CONNECT_ISSUER_ID   the API key's issuer id
#   APP_STORE_CONNECT_KEY_P8      the key's .p8 file: its text, or its base64
#   AURA_IOS_BUNDLE_ID            optional; the bundle id, default ai.aura.mobile
#   AURA_BUILD_NUMBER             optional; CFBundleVersion, default a UTC timestamp
#   IOS_DISTRIBUTION_P12          optional, with the next two (all or none): an
#   IOS_DISTRIBUTION_P12_PASSWORD   Apple Distribution certificate (.p12, base64),
#   IOS_PROVISIONING_PROFILE        its password and an App Store profile
#                                   (base64), used instead of Xcode's cloud signing
#   AURA_IOS_OUT                  optional; where the archive and .ipa go
#
# `testflight` archives the Release app unsigned, then `xcodebuild
# -exportArchive` signs it (with a cloud-managed Apple Distribution
# certificate, or the one given) and uploads it to App Store Connect. The
# Release app signs in at https://zauth.zero.tech and talks to
# https://api.aura.ai. Plain bash 3, as macOS ships it.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
project="$here/Aura.xcodeproj"
bundle_id="${AURA_IOS_BUNDLE_ID:-ai.aura.mobile}"
build_number="${AURA_BUILD_NUMBER:-$(date -u +%Y%m%d%H%M)}"
out="${AURA_IOS_OUT:-${RUNNER_TEMP:-${TMPDIR:-/tmp}}/aura-ios-dist}"
docs="repos/aura-harness/docs/ios-device-testing.md"

say() { printf 'distribute: %s\n' "$*"; }
die() {
    say "$*" >&2
    exit 1
}

required="APPLE_TEAM_ID APP_STORE_CONNECT_KEY_ID APP_STORE_CONNECT_ISSUER_ID APP_STORE_CONNECT_KEY_P8"
manual="IOS_DISTRIBUTION_P12 IOS_DISTRIBUTION_P12_PASSWORD IOS_PROVISIONING_PROFILE"

# How many of the names in $1 are set and not empty.
count_set() {
    local name n=0
    for name in $1; do
        if [ -n "${!name:-}" ]; then n=$((n + 1)); fi
    done
    echo "$n"
}

# The names in $1 that are empty or unset, one line each.
list_missing() {
    local name
    for name in $1; do
        if [ -z "${!name:-}" ]; then say "  $name"; fi
    done
}

# Every setting testflight needs, or a message naming the missing ones.
check_settings() {
    if [ "$(count_set "$required")" != 4 ]; then
        say "TestFlight needs these settings, and they are missing:" >&2
        list_missing "$required" >&2
        say "Add them as repository secrets (Settings > Secrets and variables > Actions)," >&2
        die "then run the workflow again. What each one is: $docs"
    fi
    case "$(count_set "$manual")" in
        0 | 3) ;;
        *)
            say "Manual signing needs all three of $manual; missing:" >&2
            list_missing "$manual" >&2
            die "Set the missing ones, or remove all three to use Xcode's cloud signing ($docs)."
            ;;
    esac
    if ! printf '%s' "$APPLE_TEAM_ID" | grep -Eq '^[A-Z0-9]{10}$'; then
        die "APPLE_TEAM_ID isn't a team id: 10 capital letters and digits, from developer.apple.com > Account > Membership details."
    fi
    if ! printf '%s' "$APP_STORE_CONNECT_KEY_ID" | grep -Eq '^[A-Z0-9]{8,12}$'; then
        die "APP_STORE_CONNECT_KEY_ID isn't a key id (like 2X9R4HXF34): App Store Connect > Users and Access > Integrations."
    fi
    if ! printf '%s' "$bundle_id" | grep -Eq '^[A-Za-z0-9.-]+$'; then
        die "AURA_IOS_BUNDLE_ID isn't a bundle id: $bundle_id"
    fi
    say "settings: team $APPLE_TEAM_ID, bundle id $bundle_id, build $build_number, $(signing_name)"
}

signing_name() {
    if [ "$(count_set "$manual")" = 3 ]; then
        echo "signed with the given certificate and profile"
    else
        echo "signed with Xcode's cloud signing"
    fi
}

# Decode the base64 text $1 into the file $2.
decode_to() {
    printf '%s' "$1" | tr -d ' \r\n' | base64 --decode >"$2" 2>/dev/null ||
        die "$3 isn't valid base64"
}

# The API key as the .p8 file xcodebuild reads; echoes its path.
write_key() {
    local dir="$out/private_keys"
    local key="$dir/AuthKey_${APP_STORE_CONNECT_KEY_ID}.p8"
    mkdir -p "$dir"
    chmod 700 "$dir"
    case "$APP_STORE_CONNECT_KEY_P8" in
        *"-----BEGIN PRIVATE KEY-----"*)
            printf '%s\n' "$APP_STORE_CONNECT_KEY_P8" | tr -d '\r' >"$key"
            ;;
        *) decode_to "$APP_STORE_CONNECT_KEY_P8" "$key" APP_STORE_CONNECT_KEY_P8 ;;
    esac
    chmod 600 "$key"
    grep -q -- "-----BEGIN PRIVATE KEY-----" "$key" ||
        die "APP_STORE_CONNECT_KEY_P8 isn't a .p8 key: paste the whole AuthKey_${APP_STORE_CONNECT_KEY_ID}.p8 file, or its base64"
    echo "$key"
}

keychain=""
cleanup() {
    if [ -n "$keychain" ]; then
        security delete-keychain "$keychain" >/dev/null 2>&1 || true
    fi
    rm -rf "$out/private_keys" "$out/signing"
}

# Import the given certificate into a keychain of this run's own and
# install the profile, whose UUID it keeps in $profile_uuid.
profile_uuid=""
install_manual_signing() {
    local dir="$out/signing" password profiles
    mkdir -p "$dir"
    chmod 700 "$dir"
    decode_to "$IOS_DISTRIBUTION_P12" "$dir/distribution.p12" IOS_DISTRIBUTION_P12
    decode_to "$IOS_PROVISIONING_PROFILE" "$dir/profile.mobileprovision" IOS_PROVISIONING_PROFILE
    keychain="$dir/aura-signing.keychain-db"
    password="$(uuidgen)"
    security create-keychain -p "$password" "$keychain"
    security set-keychain-settings -lut 21600 "$keychain"
    security unlock-keychain -p "$password" "$keychain"
    security import "$dir/distribution.p12" -P "$IOS_DISTRIBUTION_P12_PASSWORD" \
        -A -t cert -f pkcs12 -k "$keychain" >/dev/null ||
        die "IOS_DISTRIBUTION_P12 didn't import: check IOS_DISTRIBUTION_P12_PASSWORD"
    security set-key-partition-list -S apple-tool:,apple: -k "$password" "$keychain" >/dev/null
    # shellcheck disable=SC2046 # the keychain list is paths without spaces
    security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')
    security cms -D -i "$dir/profile.mobileprovision" >"$dir/profile.plist" ||
        die "IOS_PROVISIONING_PROFILE isn't a provisioning profile"
    profile_uuid="$(plutil -extract UUID raw -o - "$dir/profile.plist")"
    for profiles in "$HOME/Library/MobileDevice/Provisioning Profiles" \
        "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles"; do
        mkdir -p "$profiles"
        cp "$dir/profile.mobileprovision" "$profiles/$profile_uuid.mobileprovision"
    done
}

# ExportOptions.plist for an App Store Connect upload; $1 is the
# profile's UUID for manual signing, empty for cloud signing.
export_options() {
    local signing
    if [ -n "$1" ]; then
        signing="<key>signingStyle</key><string>manual</string>
	<key>signingCertificate</key><string>Apple Distribution</string>
	<key>provisioningProfiles</key><dict><key>$bundle_id</key><string>$1</string></dict>"
    else
        signing="<key>signingStyle</key><string>automatic</string>"
    fi
    cat <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>method</key><string>app-store-connect</string>
	<key>destination</key><string>upload</string>
	<key>teamID</key><string>$APPLE_TEAM_ID</string>
	$signing
	<key>uploadSymbols</key><true/>
	<key>manageAppVersionAndBuildNumber</key><false/>
</dict>
</plist>
EOF
}

# The Release app for a device, as `xcodebuild $1` with signing off.
build_release() {
    local action="$1"
    shift
    xcodebuild -project "$project" -scheme Aura -configuration Release \
        -destination 'generic/platform=iOS' \
        PRODUCT_BUNDLE_IDENTIFIER="$bundle_id" CURRENT_PROJECT_VERSION="$build_number" \
        CODE_SIGNING_ALLOWED=NO "$@" "$action"
}

testflight() {
    check_settings
    rm -rf "$out"
    mkdir -p "$out"
    trap cleanup EXIT
    local key
    key="$(write_key)"
    if [ "$(count_set "$manual")" = 3 ]; then
        install_manual_signing
    fi
    export_options "$profile_uuid" >"$out/ExportOptions.plist"
    say "archiving the Release app"
    build_release archive -archivePath "$out/Aura.xcarchive" DEVELOPMENT_TEAM="$APPLE_TEAM_ID"
    say "signing and uploading build $build_number to App Store Connect"
    xcodebuild -exportArchive -archivePath "$out/Aura.xcarchive" \
        -exportPath "$out/export" -exportOptionsPlist "$out/ExportOptions.plist" \
        -allowProvisioningUpdates -authenticationKeyPath "$key" \
        -authenticationKeyID "$APP_STORE_CONNECT_KEY_ID" \
        -authenticationKeyIssuerID "$APP_STORE_CONNECT_ISSUER_ID"
    say "uploaded $bundle_id 0.1.0 ($build_number). It shows in TestFlight once App Store Connect has processed it (5 to 30 minutes)."
}

unsigned_ipa() {
    rm -rf "$out"
    mkdir -p "$out/ipa/Payload"
    say "building the unsigned Release app"
    build_release build -derivedDataPath "$out/derived"
    cp -R "$out/derived/Build/Products/Release-iphoneos/Aura.app" "$out/ipa/Payload/"
    (cd "$out/ipa" && zip -qry ../Aura-unsigned.ipa Payload)
    say "wrote $out/Aura-unsigned.ipa ($bundle_id, build $build_number)"
}

case "${1:-}" in
    testflight) testflight ;;
    unsigned-ipa) unsigned_ipa ;;
    check) check_settings ;;
    *)
        sed -n '4,6p' "$0" | sed 's/^# \{0,1\}//' >&2
        exit 2
        ;;
esac
