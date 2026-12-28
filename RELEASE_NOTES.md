# Oxify 0.2.4

## What’s new

- **Lyrics in the big player:** In the Spotify and Glass themes, lyrics now sit and look as they do in the Music theme.
- **Centered player beside lyrics:** In the Spotify and Glass themes, the cover and controls are now centered next to the lyrics instead of leaning left.
- **Now Playing button in Spotify:** The strip at the right edge is gone. A button in the playback bar and the big player opens and closes the panel, and the page uses the full width while it is closed.
- **Full screen with lyrics:** The Spotify and Glass themes now keep their own controls in full screen while lyrics are shown.
- **Glass big player:** The library now slides away whenever the big player is open.
- **Faster cover pop-up:** The large cover pop-up now appears and follows the pointer much faster.
- **Smoother Music theme player:** Less is drawn behind the big player while it slides up.
- **What’s new on demand:** Open these notes again from Settings, under About Oxify.
- **More reliable What’s new pop-up:** It no longer waits for Home to load, and counts as read only after you close it.
- **Full list in the app:** The What’s new pop-up now shows every change instead of the first three.

- **Search inside playlists and Liked Songs:** Filter tracks by title, artist, or album directly in a playlist/Liked Songs view. Matching is case-insensitive, supports Polish-character folding, and matches multiple words across fields. Clearing the filter restores the normal list/sort. Playing a filtered result keeps the full playlist/order context (next/previous continue through the full source order), and duplicate tracks start at the correct occurrence. The Apple “Find in playlist” toolbar filter is preserved and uses the same queue-preserving playback behavior.
- **Liked Songs glass moods and smoother list transitions:** Liked Songs gained glass mood controls, with animated list transitions and rising cover visuals when browsing/sorting.
- **Live download/export progress in lists:** Track rows and list controls show live export/download progress while downloads are running.
- **Playback tempo control:** Songs can be played at a different tempo/speed, with tempo controls integrated into playback/UI.
- **Loudness normalization (Spotify-like volume):** Added an option to play songs at a consistent loudness similar to Spotify, including the follow-up fix to match Spotify desktop loudness behavior more closely.
- **Unavailable track handling is safer:** Unavailable/broken tracks are detected more reliably, dimmed/labeled in the UI, and skipped instead of playing the wrong file or getting stuck.
- **EQ / library filter / playback status improvements:** Optimized EQ, library filtering, and playback status update paths; added/finished the “Warmth” EQ label across all supported languages.
- **Friends listening activity:** Added a Friends listening activity view/pane with sidebar/toolbar access, live activity updates, and color-theme accent support; the Listening Activity button was moved to the Music sidebar footer next to the profile area.
- **App icon picker (Liquid Glass O-ring icons):** Added an app icon picker with new custom icon variants (classic, dark, graphite, midnight, silver), plus icon setup/install/tray integration.
- **Icon fixes:** Fixed Windows icon metadata/marker issues, added missing small ICO sizes and rounded icon alpha masking, and fixed bundled icon cleanup detection.
- **Menu action icons:** Every menu action now has its own icon.
- **macOS window/sidebar polish:** Translucent sidebar on macOS and lighter window frames.
- **Music theme layout tweak:** Track columns in the Music theme are more compact.
- **Pick/cover visual polish:** Pick covers fade seamlessly into their tinted title footer.
- **UI/rendering interaction improvements:** General UI/rendering/scroll/interaction polish across the glass UI and app views (including smoother/cleaner behavior in affected panels and lists).
- **Jajanken color theme and related additions:** Added the Jajanken color theme, plus 1% volume-step support and a duplicate-add warning. Also included related macOS icon/script/packaging/docs/theme-doc updates bundled with that change.
- **Playback bar performance:** Playing bars redraw less often, stay still when unfocused, and redraw less when the window is behind another window.
- **Media control cover proxying:** System media-control cover art is fetched through the configured proxy path (export cover fetch also uses the proxy path).
- **Compressed Spotify responses:** Spotify API responses request gzip compression for lower network transfer.
- **Release build optimization:** Release builds use thin LTO with a single codegen unit.
- **Media controls/wake reliability:** Pause/skip/now-playing state is reported more reliably to system media controls/tray/Discord, including when the window is covered or after wake/resume.
- **macOS tray icon fix:** Added the missing macOS tray icon asset.
- **Playback test stability fix:** Fixed a seek/blend timing issue in playback tests.
