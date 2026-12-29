# Changelog

Notable changes are recorded here.

## [0.6.0](https://github.com/Berkayr/ai-usage-widget/compare/v0.5.0...v0.6.0) (2026-12-29)


### Features

* ask the native widget's first start which providers to track ([f825e8c](https://github.com/Berkayr/ai-usage-widget/commit/f825e8c449bb28b598b85fb459d5f0113d1745a7))
* **core:** add the native quotacore command line ([3c7ba4d](https://github.com/Berkayr/ai-usage-widget/commit/3c7ba4d3472e97a2f3ca79f5dd32044d91b077b8))
* **core:** add the rust foundation for the quota collector ([57038e6](https://github.com/Berkayr/ai-usage-widget/commit/57038e64913a9dfd6ff9697a04bf1a0e5b2d2f92))
* **core:** answer calls on the session bus ([b7babdb](https://github.com/Berkayr/ai-usage-widget/commit/b7babdb5d9e6b290a386e3e058224ac0ee21d875))
* **core:** port notifications and their delivery ([4f08b7f](https://github.com/Berkayr/ai-usage-widget/commit/4f08b7f121c31e5a02a21375b73fabe44ea07b7c))
* **core:** port quota history, samples, forecast and pace ([4366e12](https://github.com/Berkayr/ai-usage-widget/commit/4366e125be5c347dfdc659a1c86e6ed031be6755))
* **core:** port the agent queue and daily quote ([62e768a](https://github.com/Berkayr/ai-usage-widget/commit/62e768a020a8b88b29ffecc8a2f345382d864e92))
* **core:** port the collector and service status checks ([6663f0c](https://github.com/Berkayr/ai-usage-widget/commit/6663f0c5e253fc77aa7d918951c53e5b6710f0ee))
* **core:** port the providers and local history to rust ([8522ba7](https://github.com/Berkayr/ai-usage-widget/commit/8522ba74ea26cd1f93235defbf97fd64cc491e9e))
* **core:** port the status line, panel and hook commands ([9bef7fb](https://github.com/Berkayr/ai-usage-widget/commit/9bef7fbcc6586372100bc78bfcb2626a6f44607d))
* **footprint:** add a steady Gemini stream scenario for one-hour measurements ([40b5990](https://github.com/Berkayr/ai-usage-widget/commit/40b5990b7a7f4d1b38443d3b9a629609ed7e0286))
* **history:** choose an export destination in a native dialog ([ffe59d9](https://github.com/Berkayr/ai-usage-widget/commit/ffe59d9793116ef740eac05820313b7ce41080d6))
* **history:** clarify hourly chart coverage ([cbe5898](https://github.com/Berkayr/ai-usage-widget/commit/cbe58985dfdf6edbcc6c876ef11a84fc955c9509))
* **history:** disclose computer and terminal price coverage ([9138ce7](https://github.com/Berkayr/ai-usage-widget/commit/9138ce712169ddcccb7326347931ceada9881b99))
* **history:** make the daily quota chart keyboard navigable ([1237b44](https://github.com/Berkayr/ai-usage-widget/commit/1237b44177fe56b36f6a032995cc246d3ed62410))
* **history:** name the source of each count in day details ([6f125f9](https://github.com/Berkayr/ai-usage-widget/commit/6f125f958e07a7423a98f8c98d8104dc34676ecc))
* **history:** say when a model has no known api price ([a951b19](https://github.com/Berkayr/ai-usage-widget/commit/a951b196adff009f669668506705062bff323366))
* **linux:** add an experimental widget without a web view ([9430252](https://github.com/Berkayr/ai-usage-widget/commit/9430252bc377250eab2b22bbbbb97df12affb33e))
* **linux:** collect usage inside the desktop app ([c44a524](https://github.com/Berkayr/ai-usage-widget/commit/c44a5244e5093471d71be17a56487c0ded09058d))
* **linux:** draw aurora in the native widget ([861b63d](https://github.com/Berkayr/ai-usage-widget/commit/861b63d76b18724a71b44c18e18874ee635c7337))
* **linux:** draw crisp and layer in the native widget ([55d673b](https://github.com/Berkayr/ai-usage-widget/commit/55d673b7fad93d3f3ba61e6da508fbd4e2e83dfc))
* **linux:** draw pastel pink and pebble in the native widget ([9a063d2](https://github.com/Berkayr/ai-usage-widget/commit/9a063d2457886feccea28149278b9885defbac65))
* **linux:** draw retro lcd and frosted glass in the native widget ([46a360c](https://github.com/Berkayr/ai-usage-widget/commit/46a360c1edcf9a4ce95d3744e5ba10052b00f7fb))
* **linux:** draw three monospace themes in the native widget ([3c06e71](https://github.com/Berkayr/ai-usage-widget/commit/3c06e71621d83053175ee04adaf0b370ba5b5a6b))
* **linux:** follow the desktop color scheme in the native widget ([d685a5e](https://github.com/Berkayr/ai-usage-widget/commit/d685a5eec6a4cd51ccb0b958522ebafb6addbcce))
* **linux:** place the native widget freely and by monitor ([749652f](https://github.com/Berkayr/ai-usage-widget/commit/749652f8db687cf61300710d49463217f72c00d3))
* **linux:** show the daily quote in the native widget ([7b50255](https://github.com/Berkayr/ai-usage-widget/commit/7b502557cf9ac781f4b5c7d81968eabff0614ba6))
* **linux:** show the usage history in the native widget ([0c3ec99](https://github.com/Berkayr/ai-usage-widget/commit/0c3ec99554a611fa329990cb9d3d10f98045f4e3))
* **native-widget:** send a test notification from the settings ([9818eef](https://github.com/Berkayr/ai-usage-widget/commit/9818eefe7da8cf11322448d19d034f7bbaf2ecb8))
* open the web widget where the native one cannot ([cce4a64](https://github.com/Berkayr/ai-usage-widget/commit/cce4a646033b6470e7a4a8e7e6dae2af32fad13a))
* **packaging:** ship the native widget as an opt-in second program ([c502dd9](https://github.com/Berkayr/ai-usage-widget/commit/c502dd98ed2a4f3c5b106857f76d293211db9df8))
* **panel:** show local reset times in terminal quotas ([c2e85d0](https://github.com/Berkayr/ai-usage-widget/commit/c2e85d007586f2c3c7eb187eacea9a857a510ba8))
* **settings:** add a settings window to the native widget ([28de076](https://github.com/Berkayr/ai-usage-widget/commit/28de0763cbcca5028e1d9e34336c048f2d7c6425))
* **status:** add a live quota panel for terminals ([016d036](https://github.com/Berkayr/ai-usage-widget/commit/016d036561801ac4b89723f9e7c69a66e1128ee3))
* **terminal:** leave out providers and limits hidden in the widget ([17966de](https://github.com/Berkayr/ai-usage-widget/commit/17966de88fc5431bf6cd8f3e9a83a7c2325e2431))
* **theme:** draw brutalist, glyph and compact strip natively ([ce0e6a4](https://github.com/Berkayr/ai-usage-widget/commit/ce0e6a4395a905910010cc7d3c767c5ecd1820fc))
* **theme:** draw circular rings and reactor natively ([6524832](https://github.com/Berkayr/ai-usage-widget/commit/65248326f20890333782ccca1a3014bbf4f0788d))
* **theme:** draw liquid glass in the native widget ([c989d34](https://github.com/Berkayr/ai-usage-widget/commit/c989d34187ed70e9644c602349188b6d4bc0c7f9))
* **theme:** use inter for frosted glass in the native widget ([17e5c76](https://github.com/Berkayr/ai-usage-widget/commit/17e5c765890477af413084a331a2b681518ecc05))
* **tray:** open the usage popup from the tray icon ([e1feb4b](https://github.com/Berkayr/ai-usage-widget/commit/e1feb4ba3ebf3f2ecf215ca791fcafff1845d46a))
* **tray:** show local reset dates and times ([4eef109](https://github.com/Berkayr/ai-usage-widget/commit/4eef1094b308236efd01727326177ed9b74a7faf))
* **tray:** show the tray icon and menu in the native widget ([d70fe41](https://github.com/Berkayr/ai-usage-widget/commit/d70fe41b003b0f35dec68a31b767ea7a4324518f))
* **widget:** add colors, alert levels and quiet hours to settings ([355c58d](https://github.com/Berkayr/ai-usage-widget/commit/355c58d5df5bf3cc7ed97807763a57e36dde01af))
* **widget:** add the other five shapes to the native widget ([3114f80](https://github.com/Berkayr/ai-usage-widget/commit/3114f801bd9aa5a4fe084587300e879260d2eb08))
* **widget:** finish the other shapes of the native widget ([26c6d58](https://github.com/Berkayr/ai-usage-widget/commit/26c6d58354a957d17af0e4562af3d679cccfd596))
* **widget:** list all limits and reset credits in the native widget ([676c57a](https://github.com/Berkayr/ai-usage-widget/commit/676c57a1d6b52835e9f3107db0eeef79aecc3842))
* **widget:** show quota resets as local clock times ([3b23091](https://github.com/Berkayr/ai-usage-widget/commit/3b2309137ca3b4185b1c48d04d0b15f4239c537c))
* **widget:** show service status badges in the native widget ([8a390ae](https://github.com/Berkayr/ai-usage-widget/commit/8a390ae025fbdbe47e36dd9b9f5e9395bc075e06))


### Bug Fixes

* **aur:** install the collector sources the widget runs ([85a8ca9](https://github.com/Berkayr/ai-usage-widget/commit/85a8ca92b3e6d3be3e9f10a1f9900bc4fbcc2812))
* **bar:** list a limit in the tooltip once it is set to show ([16f8472](https://github.com/Berkayr/ai-usage-widget/commit/16f8472c246f068f63bb965b4d335df8eb79a04a))
* **circle:** keep history controls clear of the dial ([0f496f9](https://github.com/Berkayr/ai-usage-widget/commit/0f496f98e247f4f23a0394f7f0f5a990b539e75e))
* clarify quota resets and harden installer acceptance ([a50e669](https://github.com/Berkayr/ai-usage-widget/commit/a50e66962f6c92ab452e0412df3d6b2874adb8ff))
* **claude:** count reset grants per expiry and skip paused ones ([55e2e28](https://github.com/Berkayr/ai-usage-widget/commit/55e2e28caf22db2509fb715b753330724da508ae))
* **claude:** keep idle sessions from overwriting newer usage ([82f4b52](https://github.com/Berkayr/ai-usage-widget/commit/82f4b521592e72fb9d71404777c1a011b0985e6d))
* **claude:** lower only the window whose drop the api confirmed ([b4ea7aa](https://github.com/Berkayr/ai-usage-widget/commit/b4ea7aa0f9047cf9c9cfc62def53d274558e9b6c))
* **codex:** keep the first local day in the six-month chart ([2cbf06b](https://github.com/Berkayr/ai-usage-widget/commit/2cbf06b618467b477e198cfe69d8406bc47c3f41))
* **codex:** rebuild local history when the time zone changes ([b8506eb](https://github.com/Berkayr/ai-usage-widget/commit/b8506eb4ea84fdadb7fe0c117f6960d2aef6675c))
* **config:** keep provider settings from another version when saving ([7d2b788](https://github.com/Berkayr/ai-usage-widget/commit/7d2b78866d0197a626b4141d48d901c06c0f10a1))
* **core:** mirror the credit rows and page titles of the panel ([b050465](https://github.com/Berkayr/ai-usage-widget/commit/b050465173818bf4d77566470c17c3a7bd8049f3))
* **forecast:** drop a stale projection without waiting for a new snapshot ([b3a93b8](https://github.com/Berkayr/ai-usage-widget/commit/b3a93b85a6a4d44a5769c6767ef28990fbf2c987))
* **gemini:** give extra pool rows room so labels and gauges do not overlap ([11eadfe](https://github.com/Berkayr/ai-usage-widget/commit/11eadfe4c9b279d73265e72cfb7ab4c6120de685))
* **gemini:** keep the plan name when a refresh omits it ([7306767](https://github.com/Berkayr/ai-usage-widget/commit/7306767d9d11fe9bc64560539f5e375d9841f52f))
* **gemini:** split agy status-line quotas into their own pools ([f4d6fc6](https://github.com/Berkayr/ai-usage-widget/commit/f4d6fc67ae684c6185b7d30a303341319cbd4cfb))
* harden quota panel, reset clock and notification delivery ([542f9dd](https://github.com/Berkayr/ai-usage-widget/commit/542f9ddbfa13c542b44b85865cbfbb433b078b14))
* **history:** align heatmap hour labels with their columns ([a259e3d](https://github.com/Berkayr/ai-usage-widget/commit/a259e3d7836ea4173f4c1a1163771300554086c0))
* **history:** compare weekly quota on weekdays measured in both weeks ([9d34ec7](https://github.com/Berkayr/ai-usage-widget/commit/9d34ec76da0bd00b34189c08ecca199a03fe91c1))
* **history:** fill the open panel height in landscape and square ([82ca86d](https://github.com/Berkayr/ai-usage-widget/commit/82ca86d85c38e5f924bf2b6901d6796e8c35499d))
* **history:** flag price estimates that cover priced tokens only ([f56990c](https://github.com/Berkayr/ai-usage-widget/commit/f56990c4e87acca1c19a7958900d21fa1592cb2c))
* **history:** hide inert range buttons on a quota-only panel ([92ad133](https://github.com/Berkayr/ai-usage-widget/commit/92ad13383666694099ce493d10e4453ee7576752))
* **history:** keep focus on range and provider controls after a redraw ([d16323c](https://github.com/Berkayr/ai-usage-widget/commit/d16323c7924eb077595043a6e684c4834087d7d0))
* **history:** keep keyboard focus on an open history card across refreshes ([435a0a0](https://github.com/Berkayr/ai-usage-widget/commit/435a0a0b6bcc9ac75c2ace4f148c96f6c07dfc50))
* **history:** keep late readings in daily peaks and protect the export source ([be7a272](https://github.com/Berkayr/ai-usage-widget/commit/be7a272e466abc78721e3f35f2b7f4754873da25))
* **history:** keep one reading on one date after a time zone change ([96efcf4](https://github.com/Berkayr/ai-usage-widget/commit/96efcf4a5616898e2bba068ceeea4486b4f49d95))
* **history:** keep the last panel toggle while its save is in flight ([0f2dfe9](https://github.com/Berkayr/ai-usage-widget/commit/0f2dfe9d7ba62bb83bd71cc090dd921835bc1b50))
* **history:** keep the selected day mark visible in forced colors ([b45e44f](https://github.com/Berkayr/ai-usage-widget/commit/b45e44f8f69ab7f3bc718b9d552cc2accd73703d))
* **history:** name only the sources that feed the selected days ([c4f1076](https://github.com/Berkayr/ai-usage-widget/commit/c4f1076686b767b9694b57feebeb18ec6248c5ca))
* **history:** round range controls and align chart labels ([fa62da0](https://github.com/Berkayr/ai-usage-widget/commit/fa62da0f5b94ddcbcf85cb18f2bc7786741cee86))
* **history:** scope the machine legend to the charted days ([6bff4fe](https://github.com/Berkayr/ai-usage-widget/commit/6bff4fe60c988698c4673c3304a520a36ec6a10b))
* **history:** show measured days and pp in the weekly comparison ([c4d1262](https://github.com/Berkayr/ai-usage-widget/commit/c4d126291ba28592ea475175c4f0456b3216e9d7))
* **history:** show that the best streak covers 180 days ([827ef51](https://github.com/Berkayr/ai-usage-widget/commit/827ef51260ce511704791740dd74bb22ff267b46))
* **install:** print a terminal command that works without FUSE 2 ([d8158b3](https://github.com/Berkayr/ai-usage-widget/commit/d8158b3b5634f5ec9b0ac0cb0a380c4807f0c51e))
* **landscape:** cap card height with history open ([fb31a88](https://github.com/Berkayr/ai-usage-widget/commit/fb31a88f5123e1b24c986ddedec4c25552afec31))
* **layout:** fit three pill cards beside the All limits button ([3e19318](https://github.com/Berkayr/ai-usage-widget/commit/3e19318f28d0762cd7fefc302792a6133e30f243))
* **layout:** keep shape controls and history panels clear of quota content ([fa7b689](https://github.com/Berkayr/ai-usage-widget/commit/fa7b6896dab9ba741bb970674aa09d3af02db38b))
* **layout:** pair quota rows only when every label fits its column ([8697a99](https://github.com/Berkayr/ai-usage-widget/commit/8697a996de4a6201f33bf799a622954ef47c8e4a))
* **limits:** show the reset-credit badge on Gemini cards ([90e2b7e](https://github.com/Berkayr/ai-usage-widget/commit/90e2b7ef3db6b700ca3f7e480cf0012ec3f7a98d))
* **linux:** keep layer-shell loaded where the desktop lacks it ([3ff91f4](https://github.com/Berkayr/ai-usage-widget/commit/3ff91f4ddebe13cf7fdd3bef575ee457e1008514))
* **linux:** keep the FUSE-free launch mode at login ([da571ea](https://github.com/Berkayr/ai-usage-widget/commit/da571ea12a932a152acb1534fbf6a01be12c5a1b))
* **linux:** keep thin borders when the native widget is scaled down ([e14f6a3](https://github.com/Berkayr/ai-usage-widget/commit/e14f6a33a2d9d739866bb997cb817ba36e41021a))
* **linux:** mention start at login before uninstalling ([771829e](https://github.com/Berkayr/ai-usage-widget/commit/771829e2903c9f012f8472d6cdd261b2e6ea04c6))
* **linux:** print uninstall commands that work when pasted ([911066d](https://github.com/Berkayr/ai-usage-widget/commit/911066d23aabdc9db02ec6ea97999718102ba24d))
* **linux:** refuse an empty --from-dir instead of downloading ([62dc373](https://github.com/Berkayr/ai-usage-widget/commit/62dc37310ff60969ad9b6bae8563246fea52c90f))
* **linux:** release the private main context after each KWin work-area query ([43f8777](https://github.com/Berkayr/ai-usage-widget/commit/43f87779ab5514f0367032364e8f0762d17da01e))
* **linux:** run the AppImage on a newer system WebKitGTK ([3f4b6c1](https://github.com/Berkayr/ai-usage-widget/commit/3f4b6c1d1974396a7c63bf7c4a7b65f4fc22d592))
* **memory:** release the quote observer and skip redraws for an already selected history range or day ([f5fbb84](https://github.com/Berkayr/ai-usage-widget/commit/f5fbb84a250515ace18edaeba76ac9cb1d4b4ea9))
* **native-widget:** count the history of split pools once ([1cbfd1b](https://github.com/Berkayr/ai-usage-widget/commit/1cbfd1b1a0ff8836479d0bfe3d301a69e4dcbadc))
* **native-widget:** end a refresh when collecting panics ([a60258a](https://github.com/Berkayr/ai-usage-widget/commit/a60258a6f45f4c78cdb45c838465063c9bea3912))
* **native-widget:** fit the quote again when the shape changes ([6f094f0](https://github.com/Berkayr/ai-usage-widget/commit/6f094f0ca6462aaa8b408c9d752b03d362c63b1d))
* **native-widget:** hide account names in the settings too ([c1b7266](https://github.com/Berkayr/ai-usage-widget/commit/c1b72668ac5e205ea7cb1e8ade7bc87ae8b01b60))
* **native-widget:** ignore the tray answer of an earlier panel ([17b98b6](https://github.com/Berkayr/ai-usage-widget/commit/17b98b62d2f4fcd65d1b13ec7736e16788cc5720))
* **native-widget:** keep first-start settings out of the settings file ([d95c458](https://github.com/Berkayr/ai-usage-widget/commit/d95c458e538b2d875a18dd46d1edd99a8e54022d))
* **native-widget:** keep running when an event arrives in parts ([a625f9b](https://github.com/Berkayr/ai-usage-widget/commit/a625f9bb3a9d34c6222b4d00508c43733ea7d202))
* **native-widget:** let a changed setting hide the widget again ([75bf3ab](https://github.com/Berkayr/ai-usage-widget/commit/75bf3abf42678eec95f611aad24c6a45531302dd))
* **native-widget:** list only the shown balances in the tray popup ([31ecb38](https://github.com/Berkayr/ai-usage-widget/commit/31ecb383fc2a90c550e64ef9322f16ed18e9fd19))
* **native-widget:** share settings with the web widget from the start ([6e4d008](https://github.com/Berkayr/ai-usage-widget/commit/6e4d008f434dbe1f9fb6119f2cf29ceda7b74bd0))
* **native-widget:** show that a refresh failed ([42731c3](https://github.com/Berkayr/ai-usage-widget/commit/42731c3346443a1cc511d414077493ce21c50f78))
* **native-widget:** undo a setting without undoing a later drag ([b3684d4](https://github.com/Berkayr/ai-usage-widget/commit/b3684d4d9c093da2c6408813efd55606e2a36208))
* **native:** drop label-keyed window state when a widget is destroyed ([0eea322](https://github.com/Berkayr/ai-usage-widget/commit/0eea322f501d4978c59a8cc574df8f09b8c05a55))
* **native:** hide pace marks that a button of the circle would cut ([14510c4](https://github.com/Berkayr/ai-usage-widget/commit/14510c4071c5e0f710ce5ad19dcfce2a0739410a))
* **native:** name the providers with a degraded service in the circle ([b238ff9](https://github.com/Berkayr/ai-usage-widget/commit/b238ff9dea23db5b5eff004c3e692a85e68966d2))
* **native:** round the limits and quote buttons as the web widget does ([78d4e0c](https://github.com/Berkayr/ai-usage-widget/commit/78d4e0c404ee2294ac528bb71e9c21c2b1e810e0))
* **notify:** drop queued alerts after a reset or once hidden ([3630c9f](https://github.com/Berkayr/ai-usage-widget/commit/3630c9f924c6fd425d99b0257f780b48027d12e4))
* **notify:** drop queued alerts once usage falls after the deadline ([f56a12f](https://github.com/Berkayr/ai-usage-widget/commit/f56a12f657ef707dfbb5bddd3bca79487a71e24f))
* **notify:** never send alerts queued for one webhook to another ([af232c0](https://github.com/Berkayr/ai-usage-widget/commit/af232c03fccfa01c728c8dac55d53cb99487d454))
* **pace:** ignore jitter in reset times ([569bc41](https://github.com/Berkayr/ai-usage-widget/commit/569bc41b264113d5367def845343333f019cd074))
* **packaging:** make the release gate check the binary AUR recipe too ([bc0bdf1](https://github.com/Berkayr/ai-usage-widget/commit/bc0bdf1ca47213cb03a3fc7cc8c9ce42fe56dc9c))
* **panel:** explain an empty panel and mark carried limits ([47930e6](https://github.com/Berkayr/ai-usage-widget/commit/47930e665f32a57aaa2e89faccd13d8daa913a00))
* **panel:** name the provider a later page continues ([1597406](https://github.com/Berkayr/ai-usage-widget/commit/159740652352576ab082350e22fc5e0d01af2741))
* **panel:** restore the terminal on signals and keep every key press ([5b7889a](https://github.com/Berkayr/ai-usage-widget/commit/5b7889a05c356e81f9db55da31046d70de7c9b3c))
* **panel:** restore the terminal when --watch is terminated ([41c40d1](https://github.com/Berkayr/ai-usage-widget/commit/41c40d1ac10be993397d3b6f33d4534d8c20d6ae))
* **panel:** show credits that have no percentage window ([6839ae3](https://github.com/Berkayr/ai-usage-widget/commit/6839ae3a40e70760ac5f9b31495deae945880af0))
* **placement:** keep size-only previews inside the work area and cap toast corner radius ([73e180e](https://github.com/Berkayr/ai-usage-widget/commit/73e180e922c875175cc98d88e6f3f2755b0684df))
* **plasma:** size the popup to fit every provider card ([350d647](https://github.com/Berkayr/ai-usage-widget/commit/350d647d0e4ed3f4d1ec6e414b42a62bd702ad08))
* **portrait:** distribute single-window card content ([5317273](https://github.com/Berkayr/ai-usage-widget/commit/531727393a6184c49feb1a10ea90afa943690395))
* **providers:** keep the Claude wait across refreshes and back off per provider ([17a6669](https://github.com/Berkayr/ai-usage-widget/commit/17a666963aed982446d8e8435f4b20da223b5542))
* **providers:** stop slow cost reports before the collection limit ([7216f28](https://github.com/Berkayr/ai-usage-widget/commit/7216f283c664dc3a23ba2802a8e3eba1d1fb1225))
* **quote:** ask for the anniversary only of the author page ([2ab7ea2](https://github.com/Berkayr/ai-usage-widget/commit/2ab7ea229f7d6d3028a43a5940de30434d0d1fe9))
* **quotes:** enlarge navigation and disable quotes in pill layout ([8d653d6](https://github.com/Berkayr/ai-usage-widget/commit/8d653d62d406671e5ac9fcf5d99b637ac86b90c2))
* **settings:** block saving while a palette field is invalid ([4d9b367](https://github.com/Berkayr/ai-usage-widget/commit/4d9b3670e383422e522a41f0c8982aa3f0499016))
* **settings:** describe tray, palette, position and reset grant rows ([038cd16](https://github.com/Berkayr/ai-usage-widget/commit/038cd16cc1099e3d05a5250554eeaf0769f695f4))
* **settings:** keep provider colors when another field is damaged ([bdfdf5d](https://github.com/Berkayr/ai-usage-widget/commit/bdfdf5d9ce7046040a6cec63b8eb23fd19fb698c))
* **settings:** keep saved palettes and widgets that cannot be read ([c920a6e](https://github.com/Berkayr/ai-usage-widget/commit/c920a6ed0da3fbc1262bffcbcb07440278c3bad7))
* **settings:** keep unreadable palettes when saving other changes ([f4ed3b7](https://github.com/Berkayr/ai-usage-widget/commit/f4ed3b7daccafb5b3377626b2150d061c74781aa))
* **settings:** reload the diagnostics after a collector change ([2636544](https://github.com/Berkayr/ai-usage-widget/commit/26365440e68ca2fc6d3a86d8c1f5525d6876367f))
* **settings:** report unverified reset-grant and history saves honestly ([79a9640](https://github.com/Berkayr/ai-usage-widget/commit/79a9640f0e8ae3461c441cf9906e53ac5fb43b3d))
* **status:** hide forecasts from snapshots older than 10 minutes ([10358c5](https://github.com/Berkayr/ai-usage-widget/commit/10358c5718a54c7754ef78243889a97ec41a0b4c))
* **statusline:** hide forecasts whose reading is over ten minutes old ([92ac9a9](https://github.com/Berkayr/ai-usage-widget/commit/92ac9a98792db726109ffad667563592d4f8ab54))
* **statusline:** never drop quota data for the config warning ([ad3e380](https://github.com/Berkayr/ai-usage-widget/commit/ad3e380bdba4dd4f3e4ec4030c1e83b48555e82f))
* **tray:** make popup corners transparent ([0c144dc](https://github.com/Berkayr/ai-usage-widget/commit/0c144dc9a040fc8f23b122ee13d0b6a88a229449))
* **widget:** call malloc_trim only on Linux ([c4b04b5](https://github.com/Berkayr/ai-usage-widget/commit/c4b04b5238ba0249ec44920c07dd1c1723dbb1ba))
* **widget:** close the popup on a click on the widget ([04f9dea](https://github.com/Berkayr/ai-usage-widget/commit/04f9dea7887e48fb4b78248c97badba8ecf7ddaf))
* **widget:** hide ring pace marks that a button would cut in half ([ff14d4a](https://github.com/Berkayr/ai-usage-widget/commit/ff14d4a59a1474332d96e1df84cecf8eac57212c))
* **widget:** keep narrow footers clear of the limits button ([68fa5a4](https://github.com/Berkayr/ai-usage-widget/commit/68fa5a446037a0db7e37c62d04f0ba109c213505))
* **widget:** keep the pill's button and badge clear of the text ([6253770](https://github.com/Berkayr/ai-usage-widget/commit/6253770a169a1ea19e946b4f6bc02bba113e09ea))
* **widget:** keep the settings click area inside the portrait header ([3209d0c](https://github.com/Berkayr/ai-usage-widget/commit/3209d0c3327ed74d5c8792f4bb239b2a6ae56738))
* **widget:** resolve relative and empty state directory overrides ([460ced8](https://github.com/Berkayr/ai-usage-widget/commit/460ced828bb849d5cb4ed743b984225c99cc6329))
* **widget:** show API balances in square, pill and circle ([fa2f7da](https://github.com/Berkayr/ai-usage-widget/commit/fa2f7da30b2b26d7f9c543cb70d580da46e36145))
* **widget:** show the plan on compact cards that have room ([a00b9b9](https://github.com/Berkayr/ai-usage-widget/commit/a00b9b994d073fa99c3e7cf2974baad7dfd2f981))
* **widget:** stop text selection and native drag on the widget surface ([b82a77d](https://github.com/Berkayr/ai-usage-widget/commit/b82a77d2022a543e2db7b8f19d50e67ff76b5a2b))
* **widget:** wait for the next poll after a failed quote read ([47ded1d](https://github.com/Berkayr/ai-usage-widget/commit/47ded1deda262b06d5c51f44f78d3384896bad90))
* **widget:** widen the click area of small buttons ([6583918](https://github.com/Berkayr/ai-usage-widget/commit/6583918d0033a8ececf59bfb11ca2cf6b92fde5b))


### Performance Improvements

* **claude:** reuse the CLI version until the claude binary changes ([79e6364](https://github.com/Berkayr/ai-usage-widget/commit/79e6364b159461971b6ebfa7e9a029a13a820ddd))
* **history:** toggle the panel without re-rendering cards and coalesce resizes ([fea5229](https://github.com/Berkayr/ai-usage-widget/commit/fea5229bb0b879976d5de707c3b191300684c3fa))
* **webkit:** load shared layout once and skip redundant fit passes on panel toggle ([cd5259b](https://github.com/Berkayr/ai-usage-widget/commit/cd5259b077285927a58769f6796c8133882c7fcd))
* **widget:** return memory to the system after each collection ([5824e36](https://github.com/Berkayr/ai-usage-widget/commit/5824e362e30547e5b8f594f879e754f4211ba9be))
* **widget:** skip redraws for timestamp-only snapshots and keep the history panel ([8576ac8](https://github.com/Berkayr/ai-usage-widget/commit/8576ac879abf0bddff8aab889194649f2a5d0d7d))


### Documentation

* **changelog:** file the old v0.1.0 notes under their version ([6892e50](https://github.com/Berkayr/ai-usage-widget/commit/6892e50b5115c1f0e2e51c5d50ea6ea1314fb13e))
* correct setup, terminal and native widget guides ([f1421fb](https://github.com/Berkayr/ai-usage-widget/commit/f1421fb00cf34ef70871f8f5652014e344a92ad4))
* correct the daily peak order ([f88d12b](https://github.com/Berkayr/ai-usage-widget/commit/f88d12b8826b400b71007504e425cf6bb41a8d93))
* explain when a release rerun is refused ([9ee4954](https://github.com/Berkayr/ai-usage-widget/commit/9ee49549e68d8b0caab35d44aee0ef975d5ccd1d))
* mention legacy settings in the full cleanup steps ([8579e3b](https://github.com/Berkayr/ai-usage-widget/commit/8579e3b850114c8f97dbf20ef2d16d7c5077462e))
* **queue:** use the packaged quotacore command first ([9d71f92](https://github.com/Berkayr/ai-usage-widget/commit/9d71f927ccbb2a38157a2da407154d9bd4f8dc01))
* shorten the native widget section ([8f5c76e](https://github.com/Berkayr/ai-usage-widget/commit/8f5c76ea5e81faaae9ad8dc8332dab71001a84a7))
* show the slint attribution badge its license asks for ([e97859e](https://github.com/Berkayr/ai-usage-widget/commit/e97859e7bacca0a60250233e66ecdcac8e3671bc))
* uninstall a script-installed AppImage without a checkout ([4e903d9](https://github.com/Berkayr/ai-usage-widget/commit/4e903d99c71bdac22f7ac6f79e065f30613876ae))
* **winget:** say that the installer is unsigned ([04990bf](https://github.com/Berkayr/ai-usage-widget/commit/04990bf1525d9c3f5545f559990b86e4f5492a53))

## [0.5.0](https://github.com/Berkayr/ai-usage-widget/compare/v0.4.0...v0.5.0) (2026-12-07)


### Features

* add optional tray icon with click-to-open usage popup ([debcf99](https://github.com/Berkayr/ai-usage-widget/commit/debcf9948ec936ebded459bf7af842ea0029509e))
* **claude:** show limit reset grants behind an opt-in setting ([089197d](https://github.com/Berkayr/ai-usage-widget/commit/089197d044192835e2a41e0286b8a04576a7c5b4))
* forecast time to limit and add statusline and status commands ([38735b6](https://github.com/Berkayr/ai-usage-widget/commit/38735b6fa723f4b58a4595dcbdecb2247e0bb567))
* **history:** add usage summaries, daily peaks and CSV/JSON export ([69cefa3](https://github.com/Berkayr/ai-usage-widget/commit/69cefa30567ce58ebd21aa0f4b913d952c15cef2))
* **limits:** list every reset credit expiring within 14 days; read Gemini banked resets ([673cf40](https://github.com/Berkayr/ai-usage-widget/commit/673cf401cb5025f732f18c5fec6be7b7ff0116d2))
* **limits:** port Claude reset grants, colour by expiry, optional card line ([9310b16](https://github.com/Berkayr/ai-usage-widget/commit/9310b16a8ce2c7c40e63d41c9bf1605c459c1da2))
* **notify:** add opt-in desktop notifications and webhook delivery ([3e47680](https://github.com/Berkayr/ai-usage-widget/commit/3e47680b4783f9047db00c1eb9b83219eecd53ee))
* **privacy:** add service status badges and a hide-account-details mode ([1499693](https://github.com/Berkayr/ai-usage-widget/commit/14996935b2508f648b7537765737630dc69fe0e5))
* **widget:** show quota forecasts and even-pace markers ([9196a0d](https://github.com/Berkayr/ai-usage-widget/commit/9196a0d4588f65cca8704818bf127f3f625e20b1))


### Bug Fixes

* **claude:** drop cached reset grants once the setting is off ([d9c0a16](https://github.com/Berkayr/ai-usage-widget/commit/d9c0a163c60f82a1ebd3e3b8d999e874f35bbecc))
* **crisp:** show usage bars and keep reset text inside the card in landscape ([7692dc9](https://github.com/Berkayr/ai-usage-widget/commit/7692dc92eb714143afd52c5db2ef9c16d2453469))
* harden first run, provider parsing and snapshot watching ([36d8f89](https://github.com/Berkayr/ai-usage-widget/commit/36d8f89cf37d8351ee49e46362122da3f264a1f0))
* **history:** draw a visible baseline for a measured 0% daily peak ([e505618](https://github.com/Berkayr/ai-usage-widget/commit/e505618163fea571cf8f600a470c0b43f3c916fe))
* **history:** give the history panel the same surface as the theme's provider cards ([d4596a8](https://github.com/Berkayr/ai-usage-widget/commit/d4596a86fd9170b2c2acccd12e84438eea10524d))
* **history:** make the history panel and inline history follow every theme ([9233232](https://github.com/Berkayr/ai-usage-widget/commit/9233232f86c9228dd4f7c723faaf1e7ed0178f49))
* **history:** refuse to export quota history with malformed lines ([fb7af77](https://github.com/Berkayr/ai-usage-widget/commit/fb7af77097551430de87e6f8713ec19fac5b44af))
* **history:** show daily quota peaks as a compact bar strip ([c369ac7](https://github.com/Berkayr/ai-usage-widget/commit/c369ac759a7d243e4a8122f0cd74b48aad744e3e))
* **history:** size history text to match the widget at every scale ([7ea52ab](https://github.com/Berkayr/ai-usage-widget/commit/7ea52ab7bd480290ef6e3ceb0e0bc5458afb6fd8))
* **pace:** keep --from-file replays out of live pace state and log ([79b9434](https://github.com/Berkayr/ai-usage-widget/commit/79b9434ad61da91411e0b77e990c285bee477405))
* **pastel:** keep pastel fills and reach bar contrast with a light outlined track ([4951877](https://github.com/Berkayr/ai-usage-widget/commit/49518778683636d7946fc49ff1046afd7a297345))
* privacy leaks, capture-time sampling, notification delivery and tray staleness found in review ([38ed065](https://github.com/Berkayr/ai-usage-widget/commit/38ed065c67a26b542d582124e09f60d6080ed8a3))
* **security:** escape theme names in segment markup and resolve CodeQL alerts ([7dbb4c6](https://github.com/Berkayr/ai-usage-widget/commit/7dbb4c6c5a311640bc23543000702491fb4826e2))
* **theme:** make Clear Glass translucent and readable in dark and light ([8cb9e43](https://github.com/Berkayr/ai-usage-widget/commit/8cb9e43b0068cd59766492e999d198b5380d0131))
* **themes:** keep Crisp reset credits and Dot Matrix titles inside card padding ([99d91de](https://github.com/Berkayr/ai-usage-widget/commit/99d91de23f4c08725a76cfd0ecdbcacc9a0629a9))
* **themes:** raise usage bar fill contrast to 3:1 in System, Clear Glass, Pastel, Aurora and Retro LCD ([7a576dd](https://github.com/Berkayr/ai-usage-widget/commit/7a576dda4e50c890736a9dfefa29775e5efd6f0d))
* **tray:** size the popup to its content and use the settings gear ([fa880ef](https://github.com/Berkayr/ai-usage-widget/commit/fa880ef89eb3f7f6a2f7b879a22d76c5e3b9957a))
* **tray:** treat old provider readings as cached and skip them in auto choice ([96a4d63](https://github.com/Berkayr/ai-usage-widget/commit/96a4d636be6aeb071be0943daa3b609750c45e89))
* **widget:** show even-pace markers on continuous bars ([2da22b0](https://github.com/Berkayr/ai-usage-widget/commit/2da22b0b8611cd126d8606fe658cda9be80f184b))
* **widget:** show missing providers only when nothing else has data ([51ade18](https://github.com/Berkayr/ai-usage-widget/commit/51ade1859bad2bd282a9fa1d5f55d679444a0c15))
* **widget:** tick reset-credit countdowns in place ([0ed525d](https://github.com/Berkayr/ai-usage-widget/commit/0ed525d620463f23af3c48e2ae0ad53807ed9214))


### Performance Improvements

* **contrast:** read each computed color once per repair pass ([6e64bd0](https://github.com/Berkayr/ai-usage-widget/commit/6e64bd00e920b3387c93c075f2785c8db2df202f))
* **widget:** redraw only what changes and drop idle work ([5373d28](https://github.com/Berkayr/ai-usage-widget/commit/5373d28c464a79a7c916b0ce3bb975daed687f1f))


### Documentation

* correct README and repository docs ([76e4a3a](https://github.com/Berkayr/ai-usage-widget/commit/76e4a3ae66ed536d6b2989236df1bdfec2d810e0))
* put light themes on the dark backdrop in the demo and gallery ([4888514](https://github.com/Berkayr/ai-usage-widget/commit/4888514098e062d6467273ec58bd7bfa53b607de))
* shorten the README around a demo and refresh screenshots ([4ca8314](https://github.com/Berkayr/ai-usage-widget/commit/4ca8314cc86bf10cccf41e19195463883093adce))
* show the history panel in Clear Glass in the demo ([57830e9](https://github.com/Berkayr/ai-usage-widget/commit/57830e9a619dc7b7203d54101862f13ee13e6dd6))
* store-ready screenshots, social preview and a shorter README ([a8feedd](https://github.com/Berkayr/ai-usage-widget/commit/a8feedd717632485a16e5074275c7d1254323ba8))

## [0.4.0](https://github.com/Berkayr/ai-usage-widget/compare/v0.3.0...v0.4.0) (2026-12-01)


### Features

* **history:** day details with per-tool token breakdown ([6edb01d](https://github.com/Berkayr/ai-usage-widget/commit/6edb01da3c252779fb15410c7b169de8d29ddb6c))


### Bug Fixes

* carry provider and widget fixes onto 0.3.0 ([956c451](https://github.com/Berkayr/ai-usage-widget/commit/956c451f4e56c3fc0b2b2fef13eddf4b19629b8f))
* keep startup quiet while provider settings load ([b809b27](https://github.com/Berkayr/ai-usage-widget/commit/b809b27d8e162b36ab7cc462095cc9e0e578c8c5))
* **linux:** place the widget from the requested size and wait for stable geometry in acceptance ([9c4ec33](https://github.com/Berkayr/ai-usage-widget/commit/9c4ec33eae7fad4af4db1803f75bdfa21ed33fd6))
* **release:** match the Cargo.lock package by its parsed name value ([9f4fe48](https://github.com/Berkayr/ai-usage-widget/commit/9f4fe486c5be39d7820822ef79ad52a1d90f7b54))
* repair provider failure handling after rebuilding on 0.3.0 ([e94ef94](https://github.com/Berkayr/ai-usage-widget/commit/e94ef9473091615c3c5b9848f498b070c67bbe36))
* tolerate tools without daily rows in day details ([6199b84](https://github.com/Berkayr/ai-usage-widget/commit/6199b849285b787a87aeb263d0d08e045ad15b21))


### Documentation

* describe released changelog behavior accurately ([bc6fe4e](https://github.com/Berkayr/ai-usage-widget/commit/bc6fe4ed9f4ec3fb47a3427aed39d3071d6c7538))

## [0.3.0](https://github.com/Berkayr/ai-usage-widget/compare/v0.2.1...v0.3.0) (2026-11-30)


### Features

* **history:** fill Codex gaps from opt-in session logs and add 3/6 month ranges ([82a5370](https://github.com/Berkayr/ai-usage-widget/commit/82a5370ddccec53c6eae1b505cd0d853cb116ba6))
* **queue:** add a local command queue that waits for quota ([2835dc2](https://github.com/Berkayr/ai-usage-widget/commit/2835dc2c07ba32fb8c99e2e7cd37a8b33397bb17))
* show all limits toggle with per-model Claude and extra Gemini/Codex limits ([a1eb57d](https://github.com/Berkayr/ai-usage-widget/commit/a1eb57daf1c76fb407f4ac434d1df319be8f9502))
* show Codex reset credits in all limits ([f075800](https://github.com/Berkayr/ai-usage-widget/commit/f075800672ae25f9c1ddbe1eba6ea24a740e4e0b))


### Bug Fixes

* **app:** replace settings files atomically and stop blocking on provider config ([9a7973c](https://github.com/Berkayr/ai-usage-widget/commit/9a7973cf32c9b5b679c02b60c906e364326f537a))
* **cli:** accept an empty provider list for configure on Python 3.10 and 3.11 ([6c2b0d7](https://github.com/Berkayr/ai-usage-widget/commit/6c2b0d7b3a4689f00baf1f578130864451ba515b))
* close open findings from the 2026-11-30 review round ([423263f](https://github.com/Berkayr/ai-usage-widget/commit/423263f2b7e0f1a1920753c5221de9a28ce5af95))
* harden provider consent, key storage and profile migration ([df34e99](https://github.com/Berkayr/ai-usage-widget/commit/df34e995aaf5dcc06cb15ac9a79d2dc716308031))
* harden provider parsers against partial, duplicate and malformed data ([bece04b](https://github.com/Berkayr/ai-usage-widget/commit/bece04b609a61c7ca38b05fa7b04778c3b546b68))
* harden quota pacing and local usage history ([00da562](https://github.com/Berkayr/ai-usage-widget/commit/00da562cdf9841c2b135a10e3cf68d467212e5e0))
* keep pre-1.0 releases minor, pin fixture line endings and run diagnostics off the main thread ([0c2ead2](https://github.com/Berkayr/ai-usage-widget/commit/0c2ead241344fc1bdbba48b2b23ae4e538e3b9aa))
* keep snapshots and settings on partial failures ([5bff4e2](https://github.com/Berkayr/ai-usage-widget/commit/5bff4e26ecf42d75eb34cda9b9e0e52bfe68a92b))
* **limits:** keep per-shape provider choice, show reset-only Codex windows, mark past resets as due ([2786b00](https://github.com/Berkayr/ai-usage-widget/commit/2786b00b1f365b7382f930c3d55e4627c8a09b90))
* preserve quota readings through malformed data and I/O errors ([7685065](https://github.com/Berkayr/ai-usage-widget/commit/7685065e1c2ec365d27b30709f0444093744f0ae))
* preserve quota snapshots and validate provider usage data ([69cfadb](https://github.com/Berkayr/ai-usage-widget/commit/69cfadb20d8e90f37d66c79febac079e145affcf))
* preserve usage history and validate quota and spend data ([487bf77](https://github.com/Berkayr/ai-usage-widget/commit/487bf77c0d29266e746cf05ead495fb1f6361aa4))
* preserve valid quotas and daily quotes on malformed input ([7b2d689](https://github.com/Berkayr/ai-usage-widget/commit/7b2d6890f669eb3ca17a715231dcebd70f7cd0d2))
* **providers:** classify provider errors consistently and document every provider's limits ([a296d92](https://github.com/Berkayr/ai-usage-widget/commit/a296d92daf9ed252cf0954702abb566e10cae963))
* **queue:** check the working directory and describe the queue's limits ([1503b66](https://github.com/Berkayr/ai-usage-widget/commit/1503b667e02eadd883afb51222d0f38a05022987))
* **settings:** keep settings clean when only the queue view opens ([665345c](https://github.com/Berkayr/ai-usage-widget/commit/665345cfaf89bd3344f8e5001168c9d22b7a3d8f))
* **settings:** keep the queue hidden in non-Linux sample previews ([d794200](https://github.com/Berkayr/ai-usage-widget/commit/d794200bc5595358dec05cef592d479700ef542d))
* **settings:** show the queue category in Linux sample previews ([a8aa2f8](https://github.com/Berkayr/ai-usage-widget/commit/a8aa2f80d2d47e2f6b11c3e636f68b0b27f4160c))
* **ui:** compact all-limits panel with bars, relative resets and a full overlay on narrow widgets ([517dcf4](https://github.com/Berkayr/ai-usage-widget/commit/517dcf4fcbf24b7b3b661099c5e8905b90dbea7f))
* validate quota values and preserve statusline input ([0f1904b](https://github.com/Berkayr/ai-usage-widget/commit/0f1904be9ab00f145025932d3afccd001049169b))


### Documentation

* lead README with install commands and add AUR package ([4645f3c](https://github.com/Berkayr/ai-usage-widget/commit/4645f3c13e907cff1b4ea7855da75c9efa80ad14))
* **queue:** note that background processes hold the worker lock ([492852f](https://github.com/Berkayr/ai-usage-widget/commit/492852fdfa5eb557ee1ab859108035d07d31135b))

## [Unreleased]

### Added

* **All limits** shows additional quotas and balances, including Claude model limits and extra Codex and Gemini pools, in a scrollable widget panel.
* The Codex section shows the reported reset credit count and the next available expiry when Codex supplies dates. Wide Portrait cards can also show the count.
* Codex history can fill gaps from local session logs with explicit permission and offers three- and six-month ranges.
* Select a day in a multi-day **All tools** chart to see per-tool totals. Missing days show an empty slot that can be selected with the keyboard.
* On Linux, the local command queue can wait for provider quota before running a command.

### Changed

* Provider status labels distinguish sign-in failures, missing subscriptions, rate limits, unavailable sources and changed responses. Cards keep the last usable reading when available.

### Fixed

* When Claude asks the app to wait, later refreshes also wait (up to 30 minutes) instead of asking again every few minutes. In `daemon` mode a failing provider no longer delays the others.
* The widget keeps its configured shape and displays available quotas while provider settings load. Provider setup opens after the settings confirm it is needed.
* Legacy migration errors are skipped and retried on the next start, and the desktop app continues to start.
* Gemini uses the file modification time to age legacy quota snapshots without a capture timestamp.
* Status-line hooks forward the original stdin bytes and enforce the input limit before starting the chained command.
* Status-line hooks close the chained command's stdin even when writing to it fails.
* Quota windows leave invalid usage percentages unknown and retain valid reset times.
* Quota meters omit unrepresentable measurements so the shared snapshot remains readable.
* Status-line hooks stop and reap the chained command if a pipe worker cannot start.
* Claude and Copilot keep valid quota readings when the subscription plan cannot be written to the shared snapshot.
* Claude status-line updates keep valid unexpired scoped quotas, omit invalid capture timestamps, and skip cached windows that cannot be written to the shared snapshot.
* Copilot uses the account reset date when a quota window has no valid reset date of its own.
* Quota providers reject malformed credentials before sending HTTP requests.
* Daily quotes keep the last successful card when the HTTP response ends before its declared length.
* Gemini keeps the last quota reading when a local snapshot has neither a usage percentage nor a valid reset time.
* Shared quota snapshots discard cached values that contain integers too large for the desktop reader.
* Claude and Codex keep counting usage after a log entry with a timestamp the operating system cannot convert.
* Gemini uses the first group with a quota measurement as its main pool when earlier groups are empty.
* OpenAI and Anthropic monthly spend reports reject responses that contain a next-page cursor without a pagination flag.
* Claude local usage history counts detailed cache writes when the aggregate is missing and ignores records whose detailed counts exceed the reported aggregate.
* OpenRouter leaves account credit balances unknown when subtraction overflows in either direction.
* Codex keeps the last account usage history when quotas refresh but the optional usage request fails or returns unusable data.
* Claude local usage history ignores rows with invalid token counts so they cannot replace valid usage from the same request.
* Quota pace ignores future capture times when deciding whether an old reading is recent enough to use.
* Codex ignores malformed subscription plan fields so they cannot make the shared quota snapshot unreadable.
* Codex retains valid cached account totals when unrelated fields in the previous history are corrupt.
* Z.ai uses valid counters to recover a missing or negative percentage and preserves measured zeroes.
* OpenAI and Anthropic monthly spend reports reject invalid or non-USD currencies instead of publishing mixed-currency totals as USD.
* Pace reports keep valid provider profiles when another provider's state has an invalid type.
* Claude and Codex usage history skips log files replaced by named pipes during collection.
* Claude and Gemini rebuild recent local usage caches that cannot be saved in the shared quota snapshot.
* Codex rebuilds invalid recent session history without interrupting quota snapshot writes.
* Future-dated Gemini usage no longer hides later entries that inherit the last valid timestamp.
* Quota pace starts a new window at the exact reset time.
* Panel output preserves usable quota readings when old snapshots contain invalid Unicode.
* Daily quotes retain the last successful card when Wikiquote sends a malformed or incomplete HTTP response.
* OpenAI and Anthropic API spend reject incomplete reports with invalid costs or pagination, including repeated page cursors.
* Codex quota refreshes on Windows keep reading when a reply arrives between pipe checks. Malformed replies are skipped, and a timed-out refresh releases its output pipe.
* JetBrains AI credit readings use the timestamp of the file that supplied the credits. If the newest file disappears before it opens, the reader tries the next newest file.
* DeepSeek rejects balance reports with a missing or invalid total instead of showing an empty successful reading.
* Pace history keeps existing entries when a single new entry exceeds the log size limit.
* Gemini quota snapshots with an invalid capture timestamp no longer appear fresh.
* Gemini keeps quota percentages when a window duration is invalid or overflows.
* Pace history skips corrupt lines and preserves valid entries when appending new records.
* Claude status-line observations retain newer quota readings when an older observation finishes late.
* The Antigravity status-line hook writes Gemini quota observations to the configured snapshot path.
* Claude local usage history keeps valid entries on both sides of a log line with invalid UTF-8.
* Claude local usage history skips overflowing token counters and retains valid token and cost totals.
* Codex local usage history ignores future-dated events before updating the cumulative token count.
* Claude and Codex local usage history preserve valid records when a log line exceeds the JSON decoder's nesting limit.
* Claude local usage history leaves unlisted model versions unpriced and retains their token counts.
* Gemini local usage history can recover a generation's time from a later step or the previous generation when a step timestamp is out of range.
* Claude local usage history skips records with invalid Unicode model names so the rest of the summary can be written as UTF-8.
* Claude local usage history opens only regular log files, avoiding stalls on named pipes.
* Gemini local usage history excludes records with out-of-range Protobuf field numbers or varints from token totals.
* Pace history records valid reset events even when earlier saved entries are malformed.
* Pace calculations use the existing window-type fallback when the reported duration is invalid.
* Panel output keeps valid quota rows when a snapshot contains malformed provider IDs.
* Pace calculations use the provider default when a configured ceiling is invalid.
* Pace reports keep valid provider data when a snapshot contains a malformed window list.
* Panel output clamps very large integer percentages to the existing 0–100 range without aborting.
* Pace calculations ignore Boolean usage values so they cannot change quota recommendations.
* Pace reports preserve other quota windows when a rolled reset date is out of range.
* Pace calculations use the current snapshot when the saved profile data has an invalid shape and clamp usage to 0–100%.
* Malformed Wikidata date fields no longer discard the daily quote pool or other valid anniversaries.
* Panel output uses its existing fallbacks when snapshot or visibility JSON exceeds the decoder's nesting limit.
* Quota collection skips loading provider HTTP helpers when every provider is disabled. Provider registry membership checks also avoid loading provider adapters.
* Malformed Wikidata author metadata no longer hides valid daily quotes or anniversaries.
* Daily quotes recover from JSON nesting errors in API responses and the local cache.
* Daily quote anniversaries require the Wikidata Gregorian calendar identifier.
* Daily quotes stay available when a cached diagnostic field has an invalid type.
* Daily quotes and anniversaries are saved even when source text contains unpaired Unicode surrogates.
* Claude and Gemini recompute local usage history when its cached timestamp is invalid or in the future.
* Gemini refreshes keep the latest usable quota line when CLI output includes diagnostics or Unicode line separators inside labels.
* Gemini keeps quota groups separate when a generated pool ID suffix is already in use.
* Provider HTTP responses that exceed the JSON decoder's nesting limit use the existing invalid-response handling.
* Unreadable Gemini quota snapshots that exceed the JSON nesting limit preserve the last known quotas and leave other providers available.
* API key files that exceed the JSON nesting limit use the existing missing-credentials handling without interrupting quota collection.
* Claude status-line observations preserve quota percentages when a reset timestamp is invalid.
* Claude quota collection uses available fallback readings when a source exceeds the JSON nesting limit.
* Stale quota collection skips malformed cached windows and still estimates resets for valid windows.
* Blank API key environment variables fall back to saved credentials.
* Claude gets the subscription plan and live quota from the same OAuth credentials when credentials are refreshed during collection.
* Invalid timestamps in Claude status-line observations and cached quota readings no longer block other available readings.
* Claude status-line readings preserve valid scoped quotas when the previous snapshot contains malformed window IDs.
* Claude quota snapshots retain valid readings when another window contains malformed Unicode.
* Claude handles very large OAuth expiry timestamps without interrupting quota collection.
* Quota window normalization preserves usage and reset time when a duration overflows.
* Pace history saves valid entries when another new entry cannot be encoded as UTF-8.
* Copilot quota and credit readings can be saved when the plan name or reset text contains malformed Unicode.
* JetBrains quota collection skips a file replaced by a named pipe during opening and reads the next available quota file.
* Stale quota records discard fields and rows that would prevent the shared snapshot from being written as valid UTF-8 JSON.
* Codex usage history ignores out-of-range token counters in rollouts, account replies, and cached readings.
* Gemini preserves quota percentages when converting extreme finite remaining fractions.
* Codex and Gemini preserve measured usage without treating oversized window durations as weekly quotas.
* HTTP protocol errors in quota providers no longer interrupt collection for other providers.
* Delayed Gemini statusline and manual refresh updates preserve newer saved quota readings.
* Codex account history uses UTC dates to discard future daily buckets before applying its 180-day limit.
* Gemini usage history counts a generation when a valid step timestamp follows a future timestamp.
* DeepSeek, Moonshot, SiliconFlow, and OpenRouter retain their last readings as stale when a refresh returns an invalid primary balance response.
* Usage history preserves valid daily token counts and marks malformed counts as unknown.
* Concurrent daily quote requests on Windows share the cached result even when the first request takes longer than the initial file-lock retry window.
* Usage history keeps hourly data unavailable on days without local records and still shows measured zeros.
* OpenAI and Anthropic retain the last complete monthly spend as stale when a refresh fails, including after a UTC month rollover.
* Usage history only shows a price estimate when the selected period contains priced data.
* Additional widgets can save cleared color and work area overrides independently of Main.
* Saved size presets use their standard scale when fine tuning is unset.
* Panel JSON stays readable when a legacy snapshot contains malformed quota metadata.
* Codex keeps waiting for account usage after a malformed app-server reply.
* Late font readiness no longer schedules a layout update after the widget is disposed.
* Screen fitting uses the same manual reservation limits and pixel rounding as native window placement.
* Usage history keeps daily totals and usable breakdowns when saved computer or model entries are malformed.
* Invalid optional daily quote cache fields no longer block the next daily refresh or discard usable fallback quotes.
* JetBrains keeps valid credits when the refill date is malformed.
* JetBrains reports unsupported quota files when the XML encoding is unknown or quota JSON is too deeply nested.
* Codex ignores malformed app-server lines and server requests when waiting for quota responses.
* Malformed quota window entries no longer prevent valid windows from appearing in the widget or Settings.
* The widget, Settings, and refresh feedback keep valid readings when a snapshot contains malformed provider rows.
* Unknown saved palette names consistently fall back to the theme's default palette.
* Settings saves an explicit reset of inherited pool visibility for an additional widget.
* Codex starts Windows command shims with the default interpreter when COMSPEC is empty.
* Copilot reports malformed quota data as a response error instead of treating the account as unsubscribed.
* Daily Wikiquote lookups close HTTP error response bodies.
* SiliconFlow rejects Boolean response codes instead of treating false as a successful balance report.
* Z.ai skips malformed window types so valid quota windows can still be saved.
* Z.ai keeps valid quota measurements when a reset timestamp is too large to convert.
* Z.ai reports 100% usage when a calculated quota percentage overflows above the limit.
* In Settings, Revert restores the settings saved on disk when Save reports a verification mismatch.
* Corrected the Linux Settings lifecycle, memory soak, and headless acceptance documentation.
* Renaming the snapshot file away from its usual path no longer prompts the widget to reread it when the file watcher reports both paths.
* JetBrains finds quota files under the default Linux config directory when XDG_CONFIG_HOME is empty or relative, and handles configured paths that contain wildcard characters.
* Codex uses another known copy of a session log when the preferred copy yields no usable events and preserves the cumulative token baseline across the history cutoff.
* Quota snapshots preserve other providers when Gemini returns metadata that cannot be written as UTF-8 JSON.
* The widget reports provider settings that were read but could not be applied, keeps applicable first-launch choices visible, and lets you retry.

## [0.2.1](https://github.com/Berkayr/ai-usage-widget/compare/v0.2.0...v0.2.1) (2026-11-28)


### Bug Fixes

* **footprint:** report unreadable PIDs and keep partial samples out of PSS ([ae9b118](https://github.com/Berkayr/ai-usage-widget/commit/ae9b118273c04cf8384613b7ed508f839711b8cf))

## [0.2.0](https://github.com/Berkayr/ai-usage-widget/compare/v0.1.0...v0.2.0) (2026-11-27)


### Features

* **history:** add opt-in Antigravity CLI usage history ([90357e0](https://github.com/Berkayr/ai-usage-widget/commit/90357e09aa36cf152e1acc15e98b3cca8c69877f))


### Bug Fixes

* **circular-rings:** wrap long pool names ([67b288e](https://github.com/Berkayr/ai-usage-widget/commit/67b288e3803e99e7e4384ff10fb0c146ebef4f27))
* **icons:** show the Kimi logo on light themes ([38b7877](https://github.com/Berkayr/ai-usage-widget/commit/38b7877bb2feb0cb28bd0a59f05fab8362dd352e))
* **linux:** destroy Settings webview on close ([c09e4ef](https://github.com/Berkayr/ai-usage-widget/commit/c09e4eff7d7b840a4bff7dbf827b4212eccb6f9b))
* **packaging:** make the panel launcher executable ([c2535be](https://github.com/Berkayr/ai-usage-widget/commit/c2535bec80123b18917cbcf55af265477ca9ae2c))
* **packaging:** point the panel launcher at installed sources ([9724012](https://github.com/Berkayr/ai-usage-widget/commit/9724012411c2d579eaeef487a469a0eda8ea0ef0))
* **panel:** keep rate-limited providers visible when all their pools are hidden ([8b3f7f0](https://github.com/Berkayr/ai-usage-widget/commit/8b3f7f057f90f570c70ab7f8f6e6fd0a9b67871f))
* **panels:** respect hidden pools in taskbar and panels ([7925f7a](https://github.com/Berkayr/ai-usage-widget/commit/7925f7a67d8fd08ee50bf68e3108af468dd6b93c))
* **plasmoid:** keep refresh failures until a refresh succeeds ([a182187](https://github.com/Berkayr/ai-usage-widget/commit/a182187bfb769d7b4c45f2e7454d49f5176137f0))
* **portrait:** restore side padding on compact cards ([f0bf053](https://github.com/Berkayr/ai-usage-widget/commit/f0bf053cdb4a14158548d973eabc66a04000dd5f))
* **widget:** close the context menu on selection and show refresh status ([7e561af](https://github.com/Berkayr/ai-usage-widget/commit/7e561af203202661fe9e1885962a4ce0a28ea4fb))
* **widget:** say checked instead of updated when no provider was remeasured ([1b00516](https://github.com/Berkayr/ai-usage-widget/commit/1b00516c3e0a7e2806f4844041186365edf7955b))
* **windows:** restore widgets minimized when a monitor is unplugged ([10ab9f4](https://github.com/Berkayr/ai-usage-widget/commit/10ab9f464acaa3b07b88d16ddd9293b0cdd7f481))

## [0.1.0](https://github.com/Berkayr/ai-usage-widget/releases/tag/v0.1.0) (2026-11-25)


### ⚠ BREAKING CHANGES

* the app identifier and settings folder changed; the autostart entry and Windows Run value are migrated automatically.

### Features

* **app:** add an optional daily quote card ([dcbb480](https://github.com/Berkayr/ai-usage-widget/commit/dcbb48077042249333112443bb2b234d8e4e1636))
* **brand:** use the countdown ring logo ([60c98d6](https://github.com/Berkayr/ai-usage-widget/commit/60c98d692d144b37296a587afedf2e629d9ba0c2))
* **claude:** add opt-in local usage history from Claude Code logs ([91b5d37](https://github.com/Berkayr/ai-usage-widget/commit/91b5d37584a9430736401821cd0c4242916267c2))
* **codex:** read daily account token history from app-server ([fbe4ab0](https://github.com/Berkayr/ai-usage-widget/commit/fbe4ab0dc78f6bf2f708211e367002355c6ba324))
* **core:** expose every quota pool and model limit ([3f43bae](https://github.com/Berkayr/ai-usage-widget/commit/3f43baeb9c1aa5ed54aa434475ff757047b954a5))
* **history:** add today view and all-tools totals, keep history on screen ([49b7d88](https://github.com/Berkayr/ai-usage-widget/commit/49b7d8872c109cc97b1b1234aaf694bc5d796ce7))
* **history:** show usage history under cards, on click or in a side panel ([aa758a4](https://github.com/Berkayr/ai-usage-widget/commit/aa758a4b0a6e1783f156291a6ebea4ecadf36f67))
* **history:** stack providers in the side panel and move the toggle into the header ([0c2e114](https://github.com/Berkayr/ai-usage-widget/commit/0c2e11444d786728afb74a539390b6e6f4678411))
* **install:** add one-line Linux installer and install smoke job ([0704e85](https://github.com/Berkayr/ai-usage-widget/commit/0704e85c2a948bc9c82c1ed975e72f4997479f34))
* **kde:** use fixed warning colors by default ([348ae9f](https://github.com/Berkayr/ai-usage-widget/commit/348ae9f76c59b9257356b6cdc1aeb4a7a3db04f0))
* **layout:** add First in list as the default featured provider ([c8c4127](https://github.com/Berkayr/ai-usage-widget/commit/c8c41275290cb3051e26ac115a9969aa3ab0f1ee))
* **layout:** add fit-to-screen size mode using the usable work area ([41673b4](https://github.com/Berkayr/ai-usage-widget/commit/41673b418adda3df1b25b4007917db2cac5981b2))
* **layout:** choose provider order and the featured provider ([33e4fc9](https://github.com/Berkayr/ai-usage-widget/commit/33e4fc91b53f5a7a91894b34ae13d25196d8879d))
* **linux:** add layer-shell widget, panel integrations and packages ([fcc9739](https://github.com/Berkayr/ai-usage-widget/commit/fcc9739bccc37e08b7e5470648ec3ec993cad576))
* **linux:** blur behind glass themes on KDE ([4395426](https://github.com/Berkayr/ai-usage-widget/commit/43954267b43e9f065f44a01e878f24d92c5462a0))
* **linux:** redesign panel widgets and add login/layer settings ([de73a57](https://github.com/Berkayr/ai-usage-widget/commit/de73a576cd0cfda58fe39395d467a6b3b71ac9e9))
* **providers:** add Z.ai, Kimi, SiliconFlow and API spend readers ([c301858](https://github.com/Berkayr/ai-usage-widget/commit/c30185846d9343008951e04086c9056828a12b26))
* **providers:** show logos and explain providers without data ([dda4e51](https://github.com/Berkayr/ai-usage-widget/commit/dda4e51ff68c314163f6d7f8734ab65b68605c6e))
* **quotacore:** add an opt-in daily quote command ([5a55339](https://github.com/Berkayr/ai-usage-widget/commit/5a55339c0a37c1d2131615116d162ccc86d1185c))
* **quotacore:** give anniversaries, works and author notes for daily quotes ([5d406a2](https://github.com/Berkayr/ai-usage-widget/commit/5d406a229fe0459326c00b78cd8dc35855a24169))
* **quote:** readable quote card, top or bottom placement, gentler size steps ([be0b3d0](https://github.com/Berkayr/ai-usage-widget/commit/be0b3d0ee1bf24ed795066a18c816fe490fab319))
* rename the app to AI Usage ([2cd4d8f](https://github.com/Berkayr/ai-usage-widget/commit/2cd4d8f49531a317a4e892ea9588415cb83239f9))
* **runtime:** bundle python on windows and prefer an existing install ([62748ae](https://github.com/Berkayr/ai-usage-widget/commit/62748aed107131e2c88ddaa3b7fe906e893ccfc4))
* **settings:** add per-widget settings model ([891581a](https://github.com/Berkayr/ai-usage-widget/commit/891581a96a439d3c1c265da2b641fe1143fe02f2))
* **settings:** choose which quota pools and limits to show ([5edc226](https://github.com/Berkayr/ai-usage-widget/commit/5edc22694d79b1d962091c9a298d64b11bc13b21))
* **settings:** give the daily quote its own tab ([284a133](https://github.com/Berkayr/ai-usage-widget/commit/284a133d06b1feee3d911a344d74cfc73b648ac1))
* **settings:** move settings into a sidebar layout ([8b858ab](https://github.com/Berkayr/ai-usage-widget/commit/8b858abc301003aef1181f95db0f559759d5714b))
* **settings:** open settings in a separate window ([3700493](https://github.com/Berkayr/ai-usage-widget/commit/3700493d9e696ca04c5da92e9e375d1800f15a7d))
* **settings:** pick, add and remove widgets per monitor ([4070479](https://github.com/Berkayr/ai-usage-widget/commit/4070479b4ef9415b6faa059c9663e96418e9c04e))
* **settings:** rework pages and make save honest ([5a63864](https://github.com/Berkayr/ai-usage-widget/commit/5a63864edc39b89e8d750b3fc75410962adcb14a))
* **settings:** split appearance into theme, colors, shape and display tabs ([830fcda](https://github.com/Berkayr/ai-usage-widget/commit/830fcdaf4ee869d5207a6b2048ccdf18c7046d05))
* **theme:** add a reactor theme and real color modes on round shapes ([71de23f](https://github.com/Berkayr/ai-usage-widget/commit/71de23f063c17c4db179cf000e446002d37472c4))
* **theme:** add a system theme as the new default ([1573734](https://github.com/Berkayr/ai-usage-widget/commit/15737347e20cbdb8574812579b086a048dbb8fe3))
* **theme:** add calm color mode and accent edge setting ([ac1d0c2](https://github.com/Berkayr/ai-usage-widget/commit/ac1d0c254fbbc8fb466cfb964496a8dab221014a))
* **theme:** add circle and pill widget shapes ([f5be6b1](https://github.com/Berkayr/ai-usage-widget/commit/f5be6b1813cebad8ee6fa5e836a76dd7e43939c1))
* **theme:** add five size presets with one fixed aspect ratio ([84cd7b5](https://github.com/Berkayr/ai-usage-widget/commit/84cd7b56c86d732ce1be2118c19cff6cea0c0c5b))
* **theme:** add landscape and square widget shapes ([e4f33f3](https://github.com/Berkayr/ai-usage-widget/commit/e4f33f31de620f6bfef50331befbf4e3351f4d5b))
* **theme:** add light appearance and light taskbar strip ([f3bd5ed](https://github.com/Berkayr/ai-usage-widget/commit/f3bd5ed1c355a06c32112d9298c9e43aa362e9a5))
* **theme:** add mono color mode and a fixed dot count ([5aec2da](https://github.com/Berkayr/ai-usage-widget/commit/5aec2dad45c22eed301669998a63dcf99650e66b))
* **theme:** add seven themes and a theme picker ([63633b9](https://github.com/Berkayr/ai-usage-widget/commit/63633b9bebb4bdc490abedee7c1a4e3af423efb6))
* **theme:** label circle arcs and let users pick provider colors ([2b8a269](https://github.com/Berkayr/ai-usage-widget/commit/2b8a269e63a5c53846e38089faacba432d604f70))
* **themes:** add 12 palettes per theme and a custom palette editor ([c4726f1](https://github.com/Berkayr/ai-usage-widget/commit/c4726f19da564abb4665d0296410b05e4b640e65))
* **themes:** add clear glass, layer, aurora, crisp, pebble, glyph and pastel ([d097972](https://github.com/Berkayr/ai-usage-widget/commit/d097972626b6cbd7f48b992ae3b08571e3fbda56))
* **themes:** turn Pastel into a pink theme with Rose, Blush and Bubblegum palettes ([f1ce790](https://github.com/Berkayr/ai-usage-widget/commit/f1ce7902631d8bcc9e550f0a28e7ae2aad7604c4))
* **window:** open a window for each extra widget ([5eedc56](https://github.com/Berkayr/ai-usage-widget/commit/5eedc56f4c2375f8f9de18a60ef54535a7c4ddae))


### Bug Fixes

* **app:** add first-run provider picker and escape snapshot text ([eca7c1b](https://github.com/Berkayr/ai-usage-widget/commit/eca7c1bc98540b5605c3987c7bcaaf21bf832cbb))
* **bar:** mark snapshots older than 10 minutes as stale ([1bab369](https://github.com/Berkayr/ai-usage-widget/commit/1bab36963a0445b42f830251928db1c1f922a83f))
* **claude:** keep an explicit 0% from the status line ([b9ac444](https://github.com/Berkayr/ai-usage-widget/commit/b9ac444c50a3466864ff67c9ab81fd937c5ff86a))
* **claude:** keep cached usage windows when falling back to the cache ([826f232](https://github.com/Berkayr/ai-usage-widget/commit/826f2324795580cdc9eed78807736a697952f057))
* **codex:** accept app-server replies in any order ([9211282](https://github.com/Berkayr/ai-usage-widget/commit/9211282b2c119d99421ad6daa62f71b0a4585107))
* **config:** always report the claude history permission as a boolean ([c478411](https://github.com/Berkayr/ai-usage-widget/commit/c478411533fd7883255a7a3865984ccf218c45f2))
* **core:** ask before reading credentials and harden local files ([d15709c](https://github.com/Berkayr/ai-usage-widget/commit/d15709c05bf3730195ee66c4574034792b912b87))
* **core:** retry atomic writes on Windows sharing violations ([90b0515](https://github.com/Berkayr/ai-usage-widget/commit/90b05155f50107080abdf3c51ee732578816901f))
* **daemon:** don't back off on disabled providers ([9145b57](https://github.com/Berkayr/ai-usage-widget/commit/9145b57e4b7338397efa9f30cd1ceac0c7dd758b))
* **history:** count the final output tokens of streamed messages ([46b88c4](https://github.com/Berkayr/ai-usage-widget/commit/46b88c4ca281556010ff5b9d8b53867f8c99563e))
* **history:** keep all-tools totals the same on every square page ([4c208e5](https://github.com/Berkayr/ai-usage-widget/commit/4c208e52938c33768c1bd1974c453ba94052d60d))
* **history:** keep yesterday's hourly usage out of today's chart ([78af9d6](https://github.com/Berkayr/ai-usage-widget/commit/78af9d6f434f4c9d252db6974510d04c04f361db))
* **history:** show missing account days as no data instead of zero ([7432279](https://github.com/Berkayr/ai-usage-widget/commit/74322794e0414e45f83e8def42aeba7fe2b01ef1))
* **history:** skip a log file that is not valid UTF-8 instead of dropping all history ([424b5ae](https://github.com/Berkayr/ai-usage-widget/commit/424b5aecbf0a8db0f973dd38f615c6371395ff5b))
* **hooks:** keep finished chained commands from reporting a timeout ([7f33a85](https://github.com/Berkayr/ai-usage-widget/commit/7f33a8509f6dda447b98ee18d3d113e7d5819f87))
* **kde:** give the expanded panel view a usable size ([050e4c9](https://github.com/Berkayr/ai-usage-widget/commit/050e4c95060c10250f81cdb2eee6f659256b7fde))
* **layer:** use provider logos instead of placeholder squares ([3a48c65](https://github.com/Berkayr/ai-usage-widget/commit/3a48c653e645323bb6d7597dfaaf2f14ab049a92))
* **layout:** fill portrait cards and scroll instead of clipping them ([5b11c2c](https://github.com/Berkayr/ai-usage-widget/commit/5b11c2c20b0ac1e4856919c9f8c8498cb0d054c1))
* **layout:** keep every shape usable at every size ([7ca965b](https://github.com/Berkayr/ai-usage-widget/commit/7ca965b002b64c02387b4c6d5e570a46d2649c6b))
* **layout:** keep extra pools inside pill and circle shapes ([fedda7b](https://github.com/Berkayr/ai-usage-widget/commit/fedda7b37007b47ed8fffd15af60e403cf161ea1))
* **layout:** keep usage cards unscrolled with a featured provider and quote ([1a094c2](https://github.com/Berkayr/ai-usage-widget/commit/1a094c27115f5349f72a18976abc8457347fc5c1))
* **layout:** keep widget size independent of theme, add strip shape ([3ecf8f2](https://github.com/Berkayr/ai-usage-widget/commit/3ecf8f219a4e49f2c31676d15592d7038eee81ab))
* **layout:** wrap quota labels when a portrait card is too narrow ([26dd4cf](https://github.com/Berkayr/ai-usage-widget/commit/26dd4cf0536d3041ed8971ccab35adb5f2f230d2))
* **linux:** draw the widget on layer-shell surfaces ([335ecfd](https://github.com/Berkayr/ai-usage-widget/commit/335ecfdaa8a768f6b3e1a246d99a37d22598e253))
* **linux:** escape desktop entry paths so unusual home folders still launch ([e5476a0](https://github.com/Berkayr/ai-usage-widget/commit/e5476a0b98194e9550baa21e1d4ac60f21bafd3d))
* **linux:** name the AppImage icon after the binary ([895e0d1](https://github.com/Berkayr/ai-usage-widget/commit/895e0d1f4b44a7e2fe00b7b0346277465827c43b))
* **linux:** stop pinning the X11 window at its first clipped height ([f0ea1d1](https://github.com/Berkayr/ai-usage-widget/commit/f0ea1d1d35b50fc287610d5af55f1c03d1b4d79d))
* **linux:** stop the snapshot watcher from re-reading in a loop ([2bedc09](https://github.com/Berkayr/ai-usage-widget/commit/2bedc09ca78dc77156b28aed01b7c4f59c316297))
* **packaging:** make the rpm installable on Fedora ([50cc371](https://github.com/Berkayr/ai-usage-widget/commit/50cc3711e6c5c46cb9e911a525a23eb23126218b))
* **portrait:** keep every card and the footer reachable on short screens ([ae4a138](https://github.com/Berkayr/ai-usage-widget/commit/ae4a1381b0469e7dfa7e287d1ccc0537e3958de9))
* **portrait:** size cards to content so the gaps go away ([a5ffa1d](https://github.com/Berkayr/ai-usage-widget/commit/a5ffa1d6db01056305dfba62ef07f1320923f8d4))
* **quotacore:** strip tilde separators from quote author and work ([c471a20](https://github.com/Berkayr/ai-usage-widget/commit/c471a20427a36b223f40b2739a22ada409cf9bc6))
* **quote:** shrink long quotes to fit and show a real ellipsis ([d7f96fe](https://github.com/Berkayr/ai-usage-widget/commit/d7f96feacd1a6c32bc178af0ba079b2f8400e057))
* **settings:** accept fractional widget scale ([eba3c5a](https://github.com/Berkayr/ai-usage-widget/commit/eba3c5af9787725b1b70fdd37310aed59b549452))
* **settings:** disable featured controls where they have no effect ([e83b151](https://github.com/Berkayr/ai-usage-widget/commit/e83b1518c13e517a632c179b09d8f77257e8ae58))
* **settings:** keep history permission in sync when a later save step fails ([90a1ae7](https://github.com/Berkayr/ai-usage-widget/commit/90a1ae7363f2ca40976ff165ad105f3e95563444))
* **settings:** keep known fields when the settings file is partial ([6a77d85](https://github.com/Berkayr/ai-usage-widget/commit/6a77d858b00bf02bda8ceee5090c0f073804af70))
* **settings:** keep old settings and re-place after resize ([14e0c65](https://github.com/Berkayr/ai-usage-widget/commit/14e0c653c47b35cb9f79162f80e9d90b300e651a))
* **settings:** move provider colors to providers, fix clipped and low-contrast controls ([52c8762](https://github.com/Berkayr/ai-usage-widget/commit/52c8762473cd8cc19714a42234dfcf0475952ec1))
* **theme:** fill the last grid cell in two-column themes ([15d1f69](https://github.com/Berkayr/ai-usage-widget/commit/15d1f695463116718c3b1464ce4a3ccee5ce674d))
* **theme:** keep all text readable on its real surface ([49a1d84](https://github.com/Berkayr/ai-usage-widget/commit/49a1d84f03204588d80854069d4b2ae678dae2a5))
* **theme:** keep digit proportions fixed at every size ([0b00aa5](https://github.com/Berkayr/ai-usage-widget/commit/0b00aa5e790be2c1f39e8d264b92426c117da05b))
* **theme:** keep hidden status badge text hidden at readable sizes ([a7a3862](https://github.com/Berkayr/ai-usage-widget/commit/a7a38621db684fa32d26bb1853420cd4cd8d37c6))
* **theme:** make the widget background opaque by default ([6c5bf07](https://github.com/Berkayr/ai-usage-widget/commit/6c5bf078f57d52394fe5e2a996d394b85bf36636))
* **themes:** keep quota labels on one line ([1bf1315](https://github.com/Berkayr/ai-usage-widget/commit/1bf1315a83ed1aa1f6975b192551d8a5b4519e2d))
* **themes:** keep reworked cards inside tight screen-fit sizes ([a924951](https://github.com/Berkayr/ai-usage-widget/commit/a9249513bd2564a9e5050ca48f93b3d24c647d5b))
* **themes:** rework aurora, crisp, layer, brutalist, reactor, rings and strip cards ([f8ed74b](https://github.com/Berkayr/ai-usage-widget/commit/f8ed74b368160db4cb4c8f8399217c365860c570))
* **widget:** hide the plan badge instead of truncating it ([df0be90](https://github.com/Berkayr/ai-usage-widget/commit/df0be905afaac80ebabe3173ce3bd13f0ea4f176))
* **widget:** keep unsaved settings previews out of shortcut saves ([5c666bb](https://github.com/Berkayr/ai-usage-widget/commit/5c666bb80e062707376ce190a7e77b7d73025a32))
* **widget:** never show sample quota after a live startup failure ([d10bfa1](https://github.com/Berkayr/ai-usage-widget/commit/d10bfa12a13c8168bac3a73e5893f4fbcb4db20f))
* **widget:** point empty states to settings instead of the core name ([0bd3819](https://github.com/Berkayr/ai-usage-widget/commit/0bd38195f2d47f6e7b65d77adf04c8800877422a))
* **widget:** stack cramped usage rows and compact the landscape quote ([7ad84dc](https://github.com/Berkayr/ai-usage-widget/commit/7ad84dc7d463f8102840a7340d5ff1300384f65c))
* **widget:** stop text overlapping across themes and add an overlap check ([9c9526e](https://github.com/Berkayr/ai-usage-widget/commit/9c9526e9fc92fe033250ca02adaf47a37b521ec2))
* **window:** remember requested size so an X11 resize is not undone ([30ccc2e](https://github.com/Berkayr/ai-usage-widget/commit/30ccc2e61d48cb0b8748f47030939124e849e7e7))
* **windows:** align the circle and pill region with the client area ([7a44ce0](https://github.com/Berkayr/ai-usage-widget/commit/7a44ce0f9da3bb92e1c8bd40c6a9235088ba2f68))
* **windows:** drop the bundled Python when switching NSIS editions ([14f2b38](https://github.com/Berkayr/ai-usage-widget/commit/14f2b380739049f535fda4173943d7b79001e4b8))
* **windows:** open settings off the main thread to avoid a WebView2 deadlock ([4df8c64](https://github.com/Berkayr/ai-usage-widget/commit/4df8c64ba746e8a0f273a6e300a2b5e9de8e1764))
* **windows:** place the widget from the requested size, not the stale one ([88dbd68](https://github.com/Berkayr/ai-usage-widget/commit/88dbd6800ef3d18d8bf807db781b0ac7ffb3835a))


### Performance Improvements

* **app:** trim webview features, timers and release binary size ([b7e8201](https://github.com/Berkayr/ai-usage-widget/commit/b7e820172b23022b7575d0498a554811e9e12924))
* **core:** skip unchanged snapshot writes and load only enabled providers ([5ae4454](https://github.com/Berkayr/ai-usage-widget/commit/5ae44549e65da5cd603bc2451485470375b3e888))


### Documentation

* add circle and pill to the shapes gallery ([b42016a](https://github.com/Berkayr/ai-usage-widget/commit/b42016a01a8e74ad4c32d4b1334a6ffac8d2bbcd))
* **design:** add logo candidates ([9948881](https://github.com/Berkayr/ai-usage-widget/commit/9948881786b41b306f92e7685d68f81c68423efd))
* **install:** drop the python requirement from windows setup ([5809ad8](https://github.com/Berkayr/ai-usage-widget/commit/5809ad898334ef101125984b999e872fba00cb67))
* **perf:** add footprint script and performance notes ([0b1b72d](https://github.com/Berkayr/ai-usage-widget/commit/0b1b72d0ad0ab06973ef7e3d9b4b9ac4811f0122))
* point installation to the releases page ([809adef](https://github.com/Berkayr/ai-usage-widget/commit/809adef802b8726290fd51417456857df4d32e7e))
* **readme:** lead with the system theme ([fc24ca6](https://github.com/Berkayr/ai-usage-widget/commit/fc24ca6b6b1c171968cf4c12c88b8c70db91efba))
* **readme:** note the Smart App Control limit on unsigned installers ([24c147e](https://github.com/Berkayr/ai-usage-widget/commit/24c147e3a4ca7da1b4a711c8b3e29cee0983fa10))
* **readme:** rewrite readme with screenshots and docs pages ([5b08b40](https://github.com/Berkayr/ai-usage-widget/commit/5b08b40bcba2ac7d753a66389b88822441bd4870))
* **readme:** show all themes in screenshots ([7ef3541](https://github.com/Berkayr/ai-usage-widget/commit/7ef3541e5c40641515c8d5ce4e98b05f12f6bd60))
* **readme:** show more themes and palettes across the page ([006d102](https://github.com/Berkayr/ai-usage-widget/commit/006d102bd55aa83f672ccf306c81430862db6328))
* record current Linux footprint measurements ([cbb5496](https://github.com/Berkayr/ai-usage-widget/commit/cbb5496607bf79de4daedd27296fc505031b2efc))
* record tested Linux platforms ([9c50fe9](https://github.com/Berkayr/ai-usage-widget/commit/9c50fe9e7157b0be010cdf961a2f4e57a8f3f908))
* refresh circle screenshots ([aaa5800](https://github.com/Berkayr/ai-usage-widget/commit/aaa5800da9518172e58b02b600bd585684560502))
* refresh readme with new themes, history and settings screenshots ([232e1a7](https://github.com/Berkayr/ai-usage-widget/commit/232e1a72af34055bf7c1086174d78e1e09ca0074))
* refresh release notes for a public repository ([6dccf73](https://github.com/Berkayr/ai-usage-widget/commit/6dccf73176207738d2e53eaabe12b8f59387d6f6))
* refresh screenshots at real window sizes ([de87544](https://github.com/Berkayr/ai-usage-widget/commit/de87544a3639befd015f6465d846e237684bb9fb))
* refresh screenshots for quotes, layout and reactor ([3925344](https://github.com/Berkayr/ai-usage-widget/commit/392534477cc1f5cf0ec8470136104927b06bb999))
* refresh screenshots for the size presets ([c77113f](https://github.com/Berkayr/ai-usage-widget/commit/c77113f35f2b4dd8d19033200e7ff28301ed324f))
* refresh screenshots, galleries and README ([58ec79a](https://github.com/Berkayr/ai-usage-widget/commit/58ec79a61b22adc38763cb97db00fa35199c7479))
* say what uninstalling keeps on Linux ([6584de7](https://github.com/Berkayr/ai-usage-widget/commit/6584de70504e43da590c7e0d7fef02cb309c6c69))
* **security:** add security model for users and reviewers ([1ba2513](https://github.com/Berkayr/ai-usage-widget/commit/1ba2513b07baae164a458d87a59c223a6d058c28))
* show widget shapes in the README ([1f09d22](https://github.com/Berkayr/ai-usage-widget/commit/1f09d22809f77698c96058ad10922911ca2a97e9))
* state the MIT license consistently ([c76100e](https://github.com/Berkayr/ai-usage-widget/commit/c76100e565ec727ebcf88522364534ce02191634))
* suggest the msi for smart app control ([68d3e6d](https://github.com/Berkayr/ai-usage-widget/commit/68d3e6dcfd8028bb585fe3ae21537b5f82497fe6))
* update for 10 themes, new sizes and settings layout ([c5dacad](https://github.com/Berkayr/ai-usage-widget/commit/c5dacad8fb32a576c43dfb9b196be5b2563490d6))
* update settings categories and Pastel Pink theme ([5bdb11a](https://github.com/Berkayr/ai-usage-widget/commit/5bdb11a60bf44425c262d64006b255dcf95a094d))

### Historical notes from the v0.1.0 tag

#### Added

- Settings widget picker with monitor selection, naming, category resets, inline removal, shared-field notes, and Save/Revert across all widgets.
- Optional per-widget settings records with validated monitor placement, inherited display overrides and widget-aware load/save commands.
- Additional widget windows synchronized at startup and on settings saves; each hides when its monitor disconnects and returns to its saved position on reconnection, recreating closed Wayland layer surfaces.

- Usage history below cards, on card activation or in an attached side panel, with optional API price estimates, model shares, activity heatmap and computer splitting.
- History settings with explicit, saved permission to read local Claude Code logs (off by default).

- Clear Glass, Layer, Aurora, Crisp, Pebble, Glyph and Pastel themes with light/dark palettes and picker previews.
- Theme-selected KDE Plasma background blur on Wayland and X11, with a tint fallback on unsupported desktops.
- Theme-selected Windows desktop Acrylic on Windows 11 and Blur on Windows 10, cleared when switching to an opaque theme.

- Windows and Linux desktop widget with seventeen themes, five shapes and shared local quota snapshots.
- Provider opt-in, palette editing/import/export, layout and placement settings.
- Panel integration sources for Plasma, GNOME Shell, Waybar, Polybar and i3blocks.

#### Fixed

- Additional widgets keep their own corner, position lock and screen reservations on Linux and Windows.
- Match KDE blur corners to the theme radius for Portrait, Landscape and Square without changing the input mask.

- Prefer the ext background-effect protocol on newer KWin sessions and restrict Wayland/X11 blur to the shared window shape mask.

#### Changed

- Route widget commands, native shape/blur/placement state, window geometry files and frontend preferences by widget identity while retaining legacy main files and Main taskbar behavior.

- Older versions discard the optional `widgets` records when saving a newer settings file.

- Group settings into six sidebar categories with remembered selection, keyboard navigation and horizontal tabs below 560 px.
- Preview settings live, with S1 row cards, accessible switches, a counted changes footer and verified persistence on Save; Revert and Discard restore saved settings.

- Inline provider logos, setup guidance for enabled providers without data, and equal Portrait card heights across themes.
- OpenRouter reports missing balance values explicitly without inventing a zero balance.

- Bolder Dot Matrix quota labels, round marks and full-width tracks.
- Refresh the README with all seventeen themes, glass, provider status, sidebar settings and three usage-history layouts, using fictional fixtures. Document optional local-log access and account-wide Codex history.
- Documentation galleries generated from fictional fixtures, with local-link and empty-space checks.

Installers, distribution packages and signing remain part of the v0.1 release plan; see the [roadmap](README.md#roadmap) and [release process](docs/releases.md).
