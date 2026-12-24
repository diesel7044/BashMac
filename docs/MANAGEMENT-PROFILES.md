# Can one macOS configuration profile enforce BashMac?

**No documented Apple payload does this.** A profile can manage supported
settings for apps that implement them, or approve parts of a separately
signed and actually installed security product. It is not a shell or
filesystem enforcement engine.

## Enrollment status check

A local `profiles status -type enrollment` check reports whether the Mac is
enrolled via DEP/ADE or MDM; **not enrolled** is compatible with a manually
installed local profile. The check does not enumerate or export installed
profiles, inspect their contents or source, contact a management service, or
change enrollment, profile, preferences or other settings.

## What Apple supports

| Mechanism | What it can do | What it cannot do here |
| --- | --- | --- |
| [Restrictions](https://developer.apple.com/documentation/devicemanagement/restrictions) | Manage particular features for which macOS implements a restriction. Apple's reference documents the legacy Siri/external intelligence controls and the supported replacement configuration keys. Applicability depends on the exact key, OS version and enrollment mode. | Having a local Siri restriction is not evidence of a supported global process policy. No documented generic restriction matches shell names, GNU flags, searches over cloud placeholders, or sudo subcommands. |
| [Managed Preferences](https://developer.apple.com/documentation/devicemanagement/managedpreferences), `com.apple.ManagedClient.preferences` | Set forced or set-once values in a specific preference domain. Apple's reference allows manual macOS installation for this payload. Use only documented or independently verified application settings. Apple Terminal itself has an explicit [shell-opening setting](https://support.apple.com/guide/terminal/change-general-settings-trmlstrtup/mac). | This cannot make arbitrary programs obey a preference or make Terminal settings apply to other terminal apps, incoming SSH, Shortcuts, app launchers or launchd. Apple has not been shown to document a managed Terminal payload for universal shell selection; the supported Terminal preference does not establish such a profile key. |
| [System Extensions policy](https://developer.apple.com/documentation/devicemanagement/systemextensions) and [Privacy Preferences Policy Control](https://developer.apple.com/documentation/devicemanagement/privacypreferencespolicycontrol) | On a properly enrolled Mac, allow explicitly identified, qualifying signed system extensions and configure documented privacy services for approved clients. These are separate payloads with their own applicability. Apple's System Extensions policy profile requires user-approved MDM and does not support manual install. | An approval payload supplies neither the executable nor event logic. It cannot grant an Apple-restricted entitlement and is not a local replacement for the already installed BashMac launcher. Do not grant broad Full Disk Access as a shortcut. |
| [Endpoint Security](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.endpoint-security.client) | Separately installed signed software with Apple's approved entitlement can observe supported events and make [allow/deny decisions](https://developer.apple.com/documentation/endpointsecurity/es_auth_result_t) for applicable authorization events. | The provisioned app must implement the decision. EXEC authorization cannot rewrite a command line, translate shell builtins that do not exec, install a kernel-wide file hydration rule, or inject an explanatory error into every shell. A command-name or executable-path rule alone cannot express safe versus unsafe grep options, target scope, or shell script intent. |
| Darwin no-materialization setting | BashMac uses a native `setiopolicy_np` materialization setting in supervised test processes. Local tests verified inheritance by child processes. | This is a runtime process/thread policy, not a documented MDM setting that can be applied to all existing OS processes via a mobileconfig. It does not establish what unrelated apps do within their own independent processes. |
| sudo and SSH configuration | They are separate local administrative/authentication mechanisms. Controlled testing can target one new launch contract at a time. | A Siri-style profile is not a sudo rule or OpenSSH ForceCommand mechanism. Avoid generic root-path overrides, broad grants and overwriting current OpenSSH/sudo configuration just to route a command translator. |

## Safe deployment design

1. **For an existing Mac:** keep any local restriction profiles unchanged. Use the verified per-app/per-runner BashMac launcher when an
   entry point independently supports it; use a separate profile/workflow
   copy, then verify and retain rollback. Unconfigured independent routes
   remain outside the BashMac launcher.
2. **Optional profile for a specific app only:** a future app that explicitly
   documents a launcher preference could be assigned a managed preference in
   its own domain. Verify the app consumes the setting and that its child
   process really inherits the no-materialization policy. Do not create a
   generic Terminal, SSH or sudo preference based on an undocumented key.
3. **Optional organization-managed product:** first obtain Apple's Endpoint
   Security entitlement for a separately signed enforcement component; build
   and validate its precise policy on an isolated Mac. If MDM is separately
   wanted, identify the exact signed bundle/team and minimum needed privacy
   grants and use documented device-channel approval payloads. Define a
   clear, pre-approved rollback and prove no business-critical login, child
   process or provider sync path breaks. This is a product/deployment project,
   not a profile that can be reused from Siri. No such payload was created or
   installed, because the currently required BashMac policy has no matching
   built-in profile.
