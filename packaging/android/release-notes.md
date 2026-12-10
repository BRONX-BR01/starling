**Starling 0.9.2: fixes for 0.9.1.**

## Install

- **Already have Starling:** tap **Update** inside the game.
- **New here, or coming from Horizon Android:** download the APK for your phone below and open it. Almost every phone takes **`starling-0.9.2-arm64-v8a.apk`**. Older 32-bit phones take `armeabi-v7a`, and x86 tablets and emulators take `x86_64` or `x86`.

## What's new in 0.9.2

### New

- **Import touch controls from Zalith Launcher 2 and MojoLauncher** (PojavLauncher's layouts too): the buttons keep their place, keys, colours and joysticks, and the layout becomes a preset in use at once.
- **Picking a key binding's key on a phone:** tapping a key binding (in Key Binds or on a native mod's settings page) opens a list of keys and mouse buttons to choose from, instead of binding the tap itself as the left button. A keyboard's key still works.
- **Game files download up to 16 at a time,** the big jars too, so preparing the game is faster.

### Fixed

- **Native mods imported from the launcher** (Import Mod, or by link) go to the native mods folder, where Compile finds them, instead of the content mods' one.
- **Skins on servers** load at once, without opening Options first, and your own skin's outer layers show (the Skin Customization toggles work again).
- **The screen's refresh rate follows the game's frame rate** on phones that ignored it (a 60 Hz screen with over 200 FPS).
- **Controllers:** Controller Settings is back on Options > Controls, and a controller no longer rumbles with Vibrate off.
- **Opening the launcher from the first-run preferences** no longer closes Starling on some phones.
- **Small GPUs (PowerVR GE8322 and others with 4096-texel textures)** no longer stop after the title screen.
