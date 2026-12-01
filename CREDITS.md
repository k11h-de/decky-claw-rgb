# Credits

No files from MSI Center M are included in this build: no pictures, icons, sounds, fonts, text or code.

What was used, only as information (read, not copied):

- `MSI Center M Installer_3.0.2610.0701.exe` (MSI's public download) →
  inner package `MSI Center M SDK.exe` → `app/API_ControlMode.dll` and `app/API_MysticLight.dll`:
  the USB ids, the command bytes, the profile layout and the light presets listed in MECHANICS.md.
- `app/UC_MysticLight.dll` (inside `MSI_Center_M_UWP_Package_3.0.61007.0_x64.msix`): the names of the
  light styles and settings shown on MSI's Mystic Light page.

The program code was written from those facts (MECHANICS.md); the look (buttons, controller preview)
is drawn with plain shapes. "MSI", "Claw" and "Mystic Light" are trademarks of Micro-Star International;
they are only named here to say which device this works with.

Libraries: macroquad (MIT/Apache-2.0), libc (MIT/Apache-2.0).
