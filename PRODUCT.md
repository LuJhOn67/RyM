# Product

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

## Users

People who listen to music for hours on their PC and phone, many of them Arabic speakers, who
want their own YouTube Music account and library without ads. (Inferred from the repo and
approved without edits, 2026-12-11.)

## Product Purpose

RyM is an ad-free YouTube Music player for Windows, Linux and Android, written in Rust. It plays
your own account's music, keeps your likes, playlists and history, and moves the music between
your PC and phone. Success: it replaces the official app for daily listening, and starts and plays
reliably on modest hardware.

## Positioning

- No ads, with your own account and library.
- Synced lyrics, with translation and romaji.
- A sound engine that mixes one song into the next like a DJ (automix, crossfade, gapless).
- Suggestions that learn from what you play and skip (RaM points).
- Arabic as a first-class language: right-to-left layout, Arabic text shaping.

## Operating Context

- Long listening sessions with the window in the background or minimized to the tray.
- The PC and phone on the same Wi-Fi: RyM Link hands the music from one to the other.
- Discord shows what's playing; a desktop widget and floating lyrics sit over other apps.
- Updates come from GitHub releases inside the app.

## Capabilities and Constraints

- Apps: RyM Slint (the main window app), RyM for Android (Kotlin, Jetpack Compose), RyM GTK
  (Linux) and RyM in the terminal. All share one Rust core: account, queue rules, suggestions,
  lyrics sources, sound settings and plugins.
- Slint: five layouts (Dusk, Noir, Flow, Top, Side), eight color themes, Liquid Glass, and custom
  themes. Software rendering; animation stops when the window is hidden, on battery saver, or with
  Less motion.
- Languages: English and Arabic, chosen in Settings.
- Sign-in through a Google window; the session is stored encrypted (DPAPI on Windows).
- Terms: "Up next" (the queue), "RaM points" (the suggestion scores), "RyM Link" (PC and phone).

## Brand Commitments

- The name RyM, its logo and its icons are its own.
- Patch notes on GitHub are written in Arabic, then English.

## Evidence on Hand

- Screenshots of every layout and theme in `docs/screenshots/`.
- A Discord server (linked in the README).
- No testimonials, user counts or benchmarks: do not invent any.

## Product Principles

- Your music, not the platform's: your account, your library, no ads.
- Light on the machine: nothing runs or animates when nobody is looking.
- Arabic and English are equal.
- One core, many apps: a rule changes once and every app follows.

## Accessibility & Inclusion

WCAG AA as the floor: keyboard reach, screen-reader labels, 4.5:1 text contrast, 3:1 for controls,
and a Less motion setting. Full right-to-left support for Arabic.
