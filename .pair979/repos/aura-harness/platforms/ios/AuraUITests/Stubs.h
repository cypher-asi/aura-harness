// The C ABI of `aura-ios-stubs` (platforms/ios/stubs/src/lib.rs): the
// stub zauth and aura-api the UI tests sign in against, in this process.
#pragma once

// Start the stubs (once) and describe them as JSON: {api, zauth, email,
// password, desktop, channel}. The string lives as long as the process;
// never free it.
const char *aura_stubs_start(void);
