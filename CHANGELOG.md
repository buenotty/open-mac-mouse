# Changelog

## 0.5.0

- On macOS 27, switching desktops is a simulated trackpad swipe: animated, following the hand while you hold and drag sideways, with the rubber band at the first and last desktop.
- A quick click no longer gets lost to a pan or a drag when the hand shakes.
- Buttons with only a click action respond as soon as they go down.

## 0.4.4

- Remote desktop apps (RustDesk, Windows App, AnyDesk, TeamViewer, Parsec) get the plain wheel, so scrolling stays precise on the other machine. A per-app rule can turn the fluid wheel back on.

## 0.4.3

- Hold a button set to the previous or next desktop to keep flipping until you let go.
- A click no longer turns into a pan when the hand moves a few pixels: panning starts after 12 px.
- The settings window no longer redraws every second, which made the Gestures page jump.
- Holding a button and dragging no longer flips desktops instead of dragging.
- Pressing a second button no longer drops the click of the first.
- Copying a new version over the app restarts it without quitting by hand.
- Builds signed with a certificate can update themselves from the Home page.

## 0.4.2

- Neutral Liquid Glass look: plain window background, glass cards and the system accent color.
- The highlight slides between tabs, and pages fade in.

## 0.4.1

- New defaults: Glide 20, Reach 40. Existing settings are kept.

## 0.4.0

- New native SwiftUI settings window with a Golden Gate look.
- Features and gestures have new names. Saved settings are kept.
- Requires macOS 14 or newer.
- Fixed scrolling past the top or bottom of a view. The trackpad imitation option that caused it was removed.
- Smoother glide: the app no longer naps in the background, and wheel handling runs at the highest priority.
- Warns when the app runs from the disk image, where it cannot start with the Mac.
- Brought back the 0.3.1 scroll feel; the 0.3.2 model felt heavy.
- New defaults closer to a trackpad: Glide 5, Reach 35, wheel direction follows macOS. Existing settings are kept.
- Opening the app replaces a copy still running from another place, such as an old disk image.
- The window shows "Needs permission" when the background agent lacks it, not only when the window does.

## 0.3.2

- New scrolling model: exponential speed slider and ease-out glide. Scrolling feels different.

## 0.3.1

- Simplified the About screen and README.

## 0.3.0

First public release.

- Smooth scrolling with adjustable smoothness and speed
- Middle and side button gestures
- Pointer speed, per-app profiles, keyboard modifiers
- Menu bar agent and open at login
- English and Portuguese
