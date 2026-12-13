# Spotlight / Raycast visual spec (researched 2026-12-13)

Source: highest-effort research subagent over Apple/Raycast docs,
reviews and UI teardowns. Apple and Raycast publish no exact launcher
geometry; values mix documented facts, teardown measurements and
screenshot estimates. Full research transcript is in the session log.

## Adopted spec for this clone

| Token | Value | Source basis |
|---|---|---|
| Outer width | 720px fixed | Raycast/Vicinae/Omni-shell precedent |
| Outer radius | 16px | Tahoe-era compromise |
| Compact height | search row only (56px panel) | Spotlight empty state |
| Header | 56px, magnifier 20px at 16px, gap 10px | Raycast teardown |
| Search text | 17px regular, placeholder white 30% | Raycast + Apple tertiary label |
| Rows | two-line 52px (title + subtitle) | Spotlight classic rows |
| Max visible rows | 8, then scroll | Raycast behaviour |
| Row icon | themed app logo; glyph tile fallback | — |
| Selected row | rgba(255,255,255,0.10), radius 8, inset 8 | Raycast (not Spotlight blue) |
| Footer | 34px, action hints with keycaps | Raycast action bar |
| Dividers | 1px rgba(255,255,255,0.09) | Raycast teardown |
| Border | 1px rgba(255,255,255,0.12-0.14) | macOS dark hairline |
| Panel background | near-black rgba(28,28,30,0.82-0.92) | Raycast canvas/panel tokens |
| Position | centred horizontally, top edge ~35% height | Spotlight/Raycast |
| Top highlight | 1px inset top rgba(255,255,255,0.18) | Liquid Glass fake (TODO) |

Height formula: panel = 56 header + 12 list padding
+ rows x 52 (+ 2px gaps) + 34 footer. Window height adds the
GPUI Wayland shadow margin of 20px on every side (see below).

Motion (not yet implemented): open fade+scale 0.97→1.0 ~160ms,
height growth ~180ms ease-out, selection swap instant.

## GPUI Wayland geometry note (measured locally)

GPUI reserves a 20px shadow margin per side (`set_window_geometry`
insets the visible rect by 20). Borderless panel content must be
inset by that margin inside the window, and window sizes must
include it. Verified by WAYLAND_DEBUG trace: visible rect
720x56 for the compact state.

## Worth stealing later

- Tahoe browse icons (Apps/Files/Actions/Clipboard) at the right
  edge on pointer move, ⌘1-4 equivalents (Alt+1..4 here)
- Raycast footer naming the primary action for the selected item
- Right-aligned accessories (paths, shortcuts) on rows
- Clipboard view (Tahoe ⌘4, retained 8h by default there)
