# Changelog

## 3.2.8-eajelly

- Updated the embedded browser and improved Linux video rendering, including NVIDIA playback on X11.
- Windows now hosts video and picture-in-picture in the application window.
- macOS releases now target Apple Silicon only. Intel users can keep using 3.2.7-eajelly.

## 3.2.7-eajelly

- Integrated upstream platform, rendering, and playback updates.
- Adjusted PiP window sizing to a 240 x 240 px minimum.

## 3.2.6-eajelly

- Updated upstream dependencies and platform APIs.
- Added resizable Windows PiP with Jellyfin controls, MPV subtitles, and topmost recovery.
- Set a control-safe minimum PiP window size based on the display dimensions, with extra width for volume controls.

## 3.2.0

- Integrated upstream lifecycle, rendering, input, and dependency updates.
- Added an app-owned picture-in-picture button independent of Jellyfin CSS.
- Reduced injected UI work by keeping PiP control state in one lightweight update path.

## 3.1.2-eajelly

- Fixed Windows PiP/miniplayer staying behind fullscreen games after using playback controls.

## 3.1.1-eajelly

- Updated authentication.

## 3.1.0-eajelly

- PiP function bug fix.
