# Design System Master File

> **LOGIC:** When building a specific page, first check `design-system/pages/[page-name].md`.
> If that file exists, its rules **override** this Master file.
> If not, strictly follow the rules below.

---

**Project:** Pirap
**Generated:** 2026-12-30 12:31:40
**Category:** API Developer Portal
**Design Dials:** Density 8/10 (Dense / Dashboard)

---

## Global Rules

### Color Palette

| Role | Hex | CSS Variable |
|------|-----|--------------|
| Primary | `#0F172A` | `--color-primary` |
| On Primary | `#FFFFFF` | `--color-on-primary` |
| Secondary | `#1E293B` | `--color-secondary` |
| On Secondary | `#FFFFFF` | `--color-on-secondary` |
| Accent/CTA | `#0B5FD0` (light), `#74B8FF` (dark) | `--color-accent` |
| On Accent/CTA | `#FFFFFF` (light), `#06264D` (dark) | `--color-on-accent` |
| Background | `#020617` | `--color-background` |
| Foreground | `#F8FAFC` | `--color-foreground` |
| Card | `#0E1223` | `--color-card` |
| Card Foreground | `#F8FAFC` | `--color-card-foreground` |
| Muted | `#1A1E2F` | `--color-muted` |
| Muted Foreground | `#94A3B8` | `--color-muted-foreground` |
| Border | `#334155` | `--color-border` |
| Destructive | `#EF4444` | `--color-destructive` |
| On Destructive | `#000000` | `--color-on-destructive` |
| Ring | `#FFFFFF` | `--color-ring` |

**Color Notes:** Code dark + endpoint green + syntax colors

### Typography

- **Heading Font:** JetBrains Mono
- **Body Font:** IBM Plex Sans
- **Mood:** code, developer, technical, precise, functional, hacker
- **Google Fonts:** [JetBrains Mono + IBM Plex Sans](https://fonts.googleapis.com/css2?family=IBM+Plex+Sans:wght@300;400;500;600;700&family=JetBrains+Mono:wght@400;500;600;700&display=swap)

**CSS Import:**
```css
@import url('https://fonts.googleapis.com/css2?family=IBM+Plex+Sans:wght@300;400;500;600;700&family=JetBrains+Mono:wght@400;500;600;700&display=swap');
```

### Spacing Variables

*Density: 8/10 — Dense / Dashboard*

| Token | Value | Usage |
|-------|-------|-------|
| `--space-xs` | `2px` / `0.125rem` | Tight gaps |
| `--space-sm` | `4px` / `0.25rem` | Icon gaps, inline spacing |
| `--space-md` | `8px` / `0.5rem` | Standard padding |
| `--space-lg` | `12px` / `0.75rem` | Section padding |
| `--space-xl` | `16px` / `1rem` | Large gaps |
| `--space-2xl` | `24px` / `1.5rem` | Section margins |
| `--space-3xl` | `32px` / `2rem` | Hero padding |

### Shadow Depths

| Level | Value | Usage |
|-------|-------|-------|
| `--shadow-sm` | `0 1px 2px rgba(0,0,0,0.05)` | Subtle lift |
| `--shadow-md` | `0 4px 6px rgba(0,0,0,0.1)` | Cards, buttons |
| `--shadow-lg` | `0 10px 15px rgba(0,0,0,0.1)` | Modals, dropdowns |
| `--shadow-xl` | `0 20px 25px rgba(0,0,0,0.15)` | Hero images, featured cards |

---

## Component Specs

### Buttons

```css
/* Primary Button */
.btn-primary {
  background: #0B5FD0;
  color: #0F172A;
  padding: 12px 24px;
  border-radius: 8px;
  font-weight: 600;
  transition: all 200ms ease;
  cursor: pointer;
}

.btn-primary:hover {
  opacity: 0.9;
  transform: translateY(-1px);
}

/* Secondary Button */
.btn-secondary {
  background: transparent;
  color: #F8FAFC;
  border: 2px solid #0F172A;
  padding: 12px 24px;
  border-radius: 8px;
  font-weight: 600;
  transition: all 200ms ease;
  cursor: pointer;
}
```

### Cards

```css
.card {
  background: #020617;
  border-radius: 12px;
  padding: 24px;
  box-shadow: var(--shadow-md);
  transition: all 200ms ease;
  cursor: pointer;
}

.card:hover {
  box-shadow: var(--shadow-lg);
  transform: translateY(-2px);
}
```

### Inputs

```css
.input {
  padding: 12px 16px;
  border: 1px solid #E2E8F0;
  border-radius: 8px;
  font-size: 16px;
  transition: border-color 200ms ease;
}

.input:focus {
  border-color: #0F172A;
  outline: none;
  box-shadow: 0 0 0 3px #0F172A20;
}
```

### Modals

```css
.modal-overlay {
  background: rgba(0, 0, 0, 0.5);
  backdrop-filter: blur(4px);
}

.modal {
  background: white;
  border-radius: 16px;
  padding: 32px;
  box-shadow: var(--shadow-xl);
  max-width: 500px;
  width: 90%;
}
```

---

## Style Guidelines

**Style:** Minimalism & Swiss Style

**Keywords:** Clean, simple, spacious, functional, white space, high contrast, geometric, sans-serif, grid-based, essential

**Best For:** Enterprise apps, dashboards, documentation sites, SaaS platforms, professional tools

**Key Effects:** Subtle hover (200-250ms), smooth transitions, sharp shadows if any, clear type hierarchy, fast loading

### Page Pattern

**Pattern Name:** App Shell (Sidebar + Filterable Data Table + Detail Panel)

- **Conversion Strategy:** Internal application workflow — optimize for scan speed, keyboard navigation, and data density rather than marketing conversion.
- **CTA Placement:** Toolbar action buttons (no marketing hero or trial CTA)
- **Section Order:** Sidebar / Top Navigation > Filter & Search Bar > KPI / Status Strip > Primary Data Table > Detail Panel

---

## Anti-Patterns (Do NOT Use)

- ❌ Buried endpoints
- ❌ Broken version switching
- ❌ missing rate-limit state

### Additional Forbidden Patterns

- ❌ **Emojis as icons** — Use SVG icons (Heroicons, Lucide, Simple Icons)
- ❌ **Missing cursor:pointer** — All clickable elements must have cursor:pointer
- ❌ **Layout-shifting hovers** — Avoid scale transforms that shift layout
- ❌ **Low contrast text** — Maintain 4.5:1 minimum contrast ratio
- ❌ **Instant state changes** — Always use transitions (150-300ms)
- ❌ **Invisible focus states** — Focus states must be visible for a11y

---

## Pre-Delivery Checklist

Before delivering any UI code, verify:

- [ ] No emojis used as icons (use SVG instead)
- [ ] All icons from consistent icon set (Heroicons/Lucide)
- [ ] `cursor-pointer` on all clickable elements
- [ ] Hover states with smooth transitions (150-300ms)
- [ ] Light mode: text contrast 4.5:1 minimum
- [ ] Focus states visible for keyboard navigation
- [ ] `prefers-reduced-motion` respected
- [ ] Responsive: 375px, 768px, 1024px, 1440px
- [ ] No content hidden behind fixed navbars
- [ ] No horizontal scroll on mobile

---

## Decided by the user (overrides the tables above)

- Accent is blue, matched to the app icon. Green means "passed" and nothing else.
- Dark theme is near black: panel `#080C13`, sunk `#05080E`, line `#1A2535`, ink `#EAF1FB`, muted `#93A4BB`.
- Dark gradients (sky, blue, indigo) go on the glass layer, the primary button, the selected row and the window rim. The areas behind long text stay plain.
- The drafts in `.hamcache/history/pirap-api-client/drafts/` hold every token.

---

## Project rules

Set by the owner. They override the generated rules above.

- **Pick one of several:** always a dropdown, never radio cards or a row of buttons. Each option shows a title and one short description. The closed control shows both when it has the width; in the top bar and the URL bar it shows the title only.
- **Not a dropdown:** tabs, on/off switches, and lists where several items can be ticked.
- **Menu badge:** the MCP icon shows how many AI edits wait for the user, on every screen. It is 18 px high in solid amber at the icon's upper right, the same number as the "Waiting for you" row, 99+ above 99, and gone at 0. The number is part of the button's accessible name.
- **Section tabs with counts (History):** one track with the sunk background and an 11 px radius, tabs 32 px high, each with the icon of its menu, its name and a count badge. The selected tab is a raised pill with accent text and a filled badge, and no tab changes width when selected. The count follows the current filters and shows 999+ above 999. Below 640 px the icons go, and below that the track scrolls. Left, Right, Home and End move between tabs.
- **Sidebar headings:** small (11.5 px, 600), muted, no icon, followed by a hairline to the edge. Rows below use the normal ink and get a surface on hover and when selected. The same on every screen with a sidebar.
- **Row actions beside a number:** a row with a count and a "…" button gives each its own slot, and the button is always visible, as in the variable table. A hover never moves, covers or replaces what a row says.
- **Buttons at the end of setting rows:** one width, 140 px, in both languages, so their left edges line up.
- **Fields at the end of setting rows:** every text field, number field and dropdown on one page has the same width, so both edges line up. A unit such as MB or ms sits inside the field at the right. A button never stands beside a field: it gets its own row.
- **Command to copy:** a full-width field in the sunken colour with the command in the code font at the left and the copy icon at the right. The whole field is the button. A note about it goes on its own line above, never beside it.
- **Collection tree:** rows are 30 px and indent 14 px a level, with a guide line under each open item. A request collection has the blue layers icon, a flow's collection the violet flow icon and the word "Flow", a folder the muted folder icon. Right-click, the three-dot button and Shift+F10 open the same menu. A command that is not available stays visible, muted, with the reason under it.
- **Several actions of one kind:** one button with a chevron that opens a menu, such as Export on the Load test screen. Each item has a title and one short description. A second click closes it, Down opens it from the keyboard, and Esc returns focus to the button. Use it from two items up; a single action stays a plain button.
- **Drag to reorder:** a 2 px accent line marks the drop place, and an outline marks a folder that takes the item in. A label with the item's name follows the pointer and gives the reason when it cannot drop. Option with Up or Down moves one place, and **Move to…** in the menu lists every folder and collection, so nothing needs dragging. A request or folder never lands outside a collection. Esc cancels, and every move offers Undo.
- **Selected option:** tinted background, accent title and a check mark. Hover and keyboard focus use a 2 px accent outline.
- **AI panel:** it opens on the right of the main area, 380 px wide (320 to 520), from the AI button in the top bar, just left of the theme button, or with ⌘J. The button stays in place on every screen and is tinted while the panel is open. Names of AI programs are plain text, never a logo.
- **Language:** the app starts in English whatever the system language is. The language dropdown is in the footer, just left of the version number, and opens upward. The top bar ends with the AI button and then the theme button. The search button is 240 px wide with its shortcut at the right end, and shrinks to no less than 118 px in a narrow window. Every string exists in English and Thai. Names and data the user typed are never translated.
- **Canvas:** everything that can be dragged also works from a dropdown or the keyboard. Solid lines are the run order, dotted violet lines are shared values, and a violet line labelled "previous round" carries one into the next round of a loop. Long grey dashes show that a step starts listening early. A value placed in a field is a violet chip with its step and name. Class names in the drafts: never reuse `.no`, which is the "No" exit.
- **Export to share (Flow):** one dialog with dropdowns on the left and the real file as a preview on the right. Exported pictures always have a white background. Blue is Start, Done and calls, amber a decision, dashed violet a loop and passed values, red a failed end. Text that is surely a secret shows as ***. Text that only might be one stays, with an amber line under the preview that names the step and leads to its field.
- **Footer bar:** 30 px, the same on every page. Left: branch, Cookies, Dev Tools. Right: keyboard shortcuts, GitHub, language, version. The workspace chooser has only the right side.
- **Keyboard shortcuts:** the keyboard button or ⌘/ opens one modal, in groups by place, with the group of the open page first and marked. Each key is its own key cap, modifiers in the macOS order ⌃ ⌥ ⇧ ⌘. Search takes a name or a key. The list comes from the same table that binds the keys.
- **Modal:** the backdrop covers the whole window, top bar and side menu included, and everything behind it is inert. Clicking the backdrop or pressing Esc does nothing: only a button in the modal closes it. Focus starts on the safe button, Tab stays inside, and focus returns to where it was. Popovers and dropdowns are not modals and still close with Esc.
- **Sidebar:** resizable by dragging its edge, 180 to 420 px, 238 px at first. One width for every menu, saved on this Mac and restored at the next start. Arrow keys resize it and a double-click resets it. A button before the workspace in the top bar, ⌘B and the View menu hide it and bring it back. One choice for every menu, saved on this Mac. The rail stays. While a name is typed in the sidebar it is shown even when hidden.
- **Side menu, lower group:** Mock Server, MCP and Settings, in that order from the top. Mock Server has its full name on two lines. All three stay in place when the other menus are reordered. A solid accent dot on the icon says that a mock is running, and the count is part of the accessible name.
