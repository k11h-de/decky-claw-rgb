# How the Claw's lights work (as MSI Center M does it)

## Where the code is

- MSI's download `MSI Center M Installer_3.0.2610.0701.exe` is an Inno Setup 6.4.2 stub
  (Delphi, x86). Its entry point `0x4ACFE0` only reads the setup header and unpacks; a string search for
  `0DB0|Mystic|RGB|LED|Light|hid` finds nothing but Delphi runtime messages (evidence
  ev_9853702b…, ev_d404d8e1…). No light code lives in it.
- Inside it: `MSI Center M UWP_3.0.61007.0.exe` (the window, `UC_MysticLight.dll`, which only forwards
  `SetDeviceLight`) and `MSI Center M SDK.exe`, which carries the service DLLs.
  `app/API_MysticLight.dll` 1.0.2604.0201 sends "SyncToLights|{json}" to
  **`app/API_ControlMode.dll`** (sha256 70c23c53…), which builds and sends the USB packets.
- `API_ControlMode.dll` is .NET (IL), so the decompile is its IL: read with Craft Anything's
  managed reader (evidence ev_b51eb814… AnimationInfo, ev_12b827d7… ProfilePacketInfo, ev_2a5fd54e…
  DeviceListener, ev_91ead60f… DeviceProxyService, ev_0e5a1158… ProfileInfo/LightProfile/KeyframeProfile/
  FunctionKeyProfile/MacroKeyProfile, ev_1f894787… LightPresetServices, ev_05d400da… MSIGamePad,
  ev_38bf892f… CommandQueue/LightsModel) and cross-checked with ILSpy's IL listing.
- "Address" below = the method's RVA in `API_ControlMode.dll` (plus its metadata token where recorded)
  and the IL offset of the constant. "estimated" marks values that are not in MSI's code.

## Device

| What | Value | Address |
|---|---|---|
| USB vendor id | 0x0DB0 (`ldc.i4 3504`) | `DeviceListener..ctor` RVA 0x2B0C, IL_0007 / IL_001D |
| Product ids | 0x1902, 0x1901 (`ldc.i4 6402`, `6401`) | `DeviceListener..ctor` RVA 0x2B0C, IL_000C / IL_0022 |
| Which interface | the one whose HID descriptor has an output report with id 15 | `DeviceListener.IsVendorSpecificDescriptor` RVA 0x2E80 |
| Packet size | 64 bytes (`ldc.i4.s 64`), byte 0 = report id 0x0F | `DeviceProxyService.GetWriteProfileCommand` RVA 0x3AA0 |
| Header | `0F 00 00 3C <cmd>` (`15, 0, 0, 60`) | `DeviceMessage..ctor` RVA 0x9AF4; `ProfilePacketInfo..ctor` 0x06000281 RVA 0x8498 |

## Commands used for light

| Command | Byte | Body | Address |
|---|---|---|---|
| Read profile | 0x04 | profile 0, offset ÷256, offset mod 256, length ≤ 55 | `DeviceProxyService.GetReadProfileCommand` RVA 0x3B6C |
| Read reply | 0x05 | same 4 bytes echoed, data from byte 9 | `DeviceMessage.CreateAckMatcher` RVA 0x9C38 |
| Write profile (RAM) | 0x21 (`ldc.i4.s 33`) | profile 1, offset ÷256, offset mod 256, length ≤ 55 (`ldc.i4.s 55`), data from byte 9 | `GetWriteProfileCommand` RVA 0x3AA0 |
| Save to flash | 0x22 (`ldc.i4.s 34`) | – | `DeviceProxyService.SyncToROM` RVA 0x3262; `SaveProfile` RVA 0x3206 = write + SyncToROM |
| Read gamepad mode | 0x26 (`ldc.i4.s 38`) → reply 0x27, mode in byte 5 | – | `DeviceProxyService.ReadCurrentMode` RVA 0x3EF7 |
| Not an acknowledgement | reply byte 4 = 244, 10, 39 or 48 | | `DeviceMessage.IsDefaultAck` RVA 0x9C8A |
| Wait / resend | 1000 ms, up to 5 resends | | `DeviceMessage.TimeoutMilliseconds`, `CommandQueue.ProcessQueue` RVA 0x9394 |

Gamepad modes: 0 Offline, 1 XInput, 2 DInput, 3 MSI, 4 Desktop, 5 BIOS, 6 Testing (`GamepadMode` enum).

## Where the light lives in the controller profile

Profile length = `58 + 8·16 + 169·2 + 30 + 32 + 883 + 9` = **1478**
(`ProfileInfo.GetProfilePacketLength` RVA 0x728E: `ldc.i4.s 58`, `8`, `2`, `30`, `32`, `9`;
`FunctionKeyProfile.GetPacketLength` RVA 0x64A0 = 8 + `MacroKeyProfile.GetPacketLength` RVA 0x6FFD `ldc.i4 161`).
Light block starts at **586**: 32 + 1 + 1 + 2 + 5 + 10 + 2 + 5 + 16·8 + 2·169 + 2·15 + 2·16
(`ProfileInfo.Parse` RVA 0x748C, read order). Length **883** = 4 × 220 + 3
(`LightProfile.GetPacketLength` RVA 0x6D64: `ldc.i4.4`, `ldc.i4.3`; `AnimationInfo.GetPacketLength`
0x060000E6 = 8 × 27 + 4; `KeyframeProfile.GetPacketLength` RVA 0x66A8 `ldc.i4.s 27`).

| Offset in block | Meaning | Address |
|---|---|---|
| 0 | active animation (0–3) | `LightProfile.Serialize` RVA 0x6E20 |
| 1 + 220·n | animation n: keyframe count; written as 1 when ≤ 0 | `AnimationInfo.Serialize` 0x060000F3 RVA 0x60B8, IL_0031–0043 |
| +1 | effect number, always 9 (`ldc.i4.s 9`) | same, IL_0049 |
| +2 | speed byte = `speedInvert(speed)`: \|max(speed,0) − 20\| kept in 0..20 | `AnimationInfo.speedInvert` 0x060000F4 RVA 0x6168 |
| +3 | brightness | same, IL_0066 |
| +4 | 8 keyframes × 9 LEDs × R,G,B | `KeyframeProfile`, `KeyframeRGB` |
| 881–882 | audio-rhythm flag, reserved byte | `LightProfile.Serialize` |

Defaults of a fresh animation: effect 9, speed 20, brightness 99 (`AnimationInfo..ctor` 0x060000F1 RVA 0x5FF6: `ldc.i4.s 9`, `20`, `99`).

Claw Licht writes only block bytes 0–220 (active index + animation 0); MSI's `WriteProfileToRAM`
(RVA 0x3338) writes only the bytes that changed, which for a light change lie inside this range.
Animations 1–3 stay untouched. Before writing, Claw Licht reads the block back and refuses if animation 0's
effect byte isn't 9, the active index isn't 0–3 or the keyframe count isn't 1–8 (my own safety check).

## On SteamOS (diagnosis of a Claw A8, controller firmware 0314, SteamOS 3.11)

- `/dev/hidraw0` = 0DB0:1901 with output report 15, bound to the kernel driver **hid-msi**
  (`drivers/hid/hid-msi.c` in Linux). InputPlumber runs as well.
- hid-msi drops "read profile" replies (0x05) that it didn't ask for itself
  (`claw_raw_event` → `claw_profile_event` returns -EINVAL), so the read-back can't work there.
  The mode reply (0x27) and write acknowledgements (0x06) do pass through.
  → With hid-msi bound, Claw Licht skips the read-back and writes directly.
- Light address by firmware, same rule as hid-msi `claw_features_supported`:
  firmware 1.66+, 2.17+ and 3.x use 0x024A (= 586, MSI Center M's layout); older firmware uses 0x01FA.
  Firmware 0314 → 586.
- Confirmed on that device: with these rules (no read-back under hid-msi, address 586) the lights change,
  both from the command line and from the Decky plugin.
- Save to flash (0x22) is sent once and never repeated. hid-msi notes that the controller confirms it only
  after the USB transfer and doesn't wait for the confirmation.

## LED order inside one keyframe

`LightPresetServices.LeftStick(ul, ur, dr, dl)` RVA 0x4D94 → [dl, dr, ur, ul];
`RightStick(ul, ur, dr, dl)` RVA 0x4DC1 → [ur, ul, dl, dr]; `Abxy` RVA 0x4E1A → 1 LED;
`GetFrameBy1Color` RVA 0x4D08 → the same colour on all 9.
So: 0–3 left ring (down-left, down-right, up-right, up-left), 4–7 right ring (up-right, up-left,
down-left, down-right), 8 ABXY.

## Styles (`MSIGamePad.SyncToLights`, RVA 0xE7C4)

"Rainbow" = MSI's Type1 preset (quarters #FF0000, #FFFF00, #00FF00, #0000FF; ABXY #FF0000).
"Own" = Type2 (the user's own colours).

| Style | Rainbow | Own colours | Speed (slow / medium / fast) | IL |
|---|---|---|---|---|
| Off | count 1, all black | – | 15, brightness 100 | `LightsModel.LightsOff` RVA 0x12830 (`ldc.i4.s 100`, `15`) |
| Steady | count 1, rainbow quarters | count 1, colour 1 on all LEDs | 17 | IL_01D4 |
| Breath | count 2: rainbow, black | count 4: colour 1, black, colour 2, black | 11 / 14 / 17 | IL_0573 / 058A / 05A1 |
| Colour cycle | count 6: #FF0000 #FFFF00 #00FF00 #00FFFF #0000FF #FF00FF | count 3: colours 1–3 | 13 / 15 / 17 | IL_0677–0701; IL_0848 / 085F / 0876 |
| Wave | count 4, quarters rotate | count 4, own 4 colours rotate | 14 / 17 / 20 | IL_09A6–0CE3; IL_13FC / 1413 / 142A |
| Info mode | count 1: #0000FF Desktop, #00FF00 XInput, #FF0000 MSI | – | 17 | IL_1441; IL_149D–1504 |

Brightness: registry `LightingBrightness` "0" → 0, anything else → 100 (IL_00CA–0130).
Before sending, MSI waits for a profile load: up to 30 tries, 100 ms apart (IL_1561–1571).

Wave clockwise: frame k shifts the four quarter colours k places on (frame 1 = c4, c1, c2, c3);
counter-clockwise shifts them back (frame 1 = c2, c3, c4, c1); ABXY takes the up-left colour
(IL_09A6–0CE3 list the frames in exactly this order).

Default own colours (`API_MysticLight.dll` `Class_HandHeld`): Steady #00FFFF · Breath #00FF80, #FFB90F ·
Colour cycle #FF0000, #FF3C3C, #FF9696 · Wave #FF0000, #FF3C3C, #FF9696, #FFFFFF.
Defaults: Rainbow, speed Medium, direction Clockwise.

## Preview only (estimated)

- Time per keyframe in the window's preview: 0.25 s + (20 − speed) × 0.12 s, fading between keyframes.
  The real timing runs in the controller's firmware, which isn't in MSI's code.
## Beyond MSI (confirmed on the device)

- Brightness 1–99: MSI never sends these values, but the controller dims in steps. This was confirmed on a
  Claw A8 (firmware 0314) with the Decky plugin's slider (steps of 10).
