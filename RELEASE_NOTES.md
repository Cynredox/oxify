# Oxify 0.2.0-alpha.2

Alpha pre-release with automatic performance tuning, custom Connect device names, and background memory reductions.

## What’s new

- **Automatic performance:** Measures per-frame GPU and CPU cost and automatically limits motion above 60 fps or trims fine glass highlights when under load. Identical frames are no longer presented.
- **Less memory in the background:** Hidden or minimized windows release unused textures, off-screen covers, and Canvas video after 20 seconds. Next tracks prefetch sequentially, and the disk cover cache prunes old and partial files.
- **Device names & fixes:** Rename Connect devices locally from the Connect panel using the inline pencil button. Also fixes theme background updates on the default theme, long history clearing, and keeping recently loaded tracks after 400+ remote plays.

## Updating from 0.2.0-alpha.1

This alpha is a manual download. Open **Settings → Check for updates** only after a stable release is published.
