---
name: "agent.rokartur.com (only site/, not the app in ade/)"
description: "The landing page in site/: two near-black eyes that follow the pointer, on white that falls into a pale tint of one bot."
colors:
  ink: "#0b0b0d"
  white: "#ffffff"
  shade: "#e4d1cf"
  soft: "#55555e"
  pill: "#cfcfd8"
  glass: "#17171b"
  glass-deep: "#050506"
  glass-hover: "#33333b"
  on-glass: "#d6d6dc"
  bea: "#d2602a"
  rex: "#2f6fe0"
  moss: "#db3f86"
  tilly: "#33803f"
  otto: "#7257e8"
typography:
  display:
    fontFamily: "Radio Canada Big, -apple-system, BlinkMacSystemFont, Segoe UI, sans-serif"
    fontSize: "clamp(58px, min(9.2vw, 14.7svh), 132px)"
    fontWeight: 600
    lineHeight: 0.96
    letterSpacing: "-0.03em"
  headline:
    fontFamily: "Radio Canada Big, -apple-system, BlinkMacSystemFont, Segoe UI, sans-serif"
    fontSize: "clamp(46px, 5.4vw, 78px)"
    fontWeight: 600
    lineHeight: 1.06
    letterSpacing: "-0.02em"
  title:
    fontFamily: "Radio Canada Big, -apple-system, BlinkMacSystemFont, Segoe UI, sans-serif"
    fontSize: "26px"
    fontWeight: 600
    lineHeight: 1.1
    letterSpacing: "-0.01em"
  lead:
    fontFamily: "Radio Canada Big, -apple-system, BlinkMacSystemFont, Segoe UI, sans-serif"
    fontSize: "clamp(22px, 2.1vw, 30px)"
    fontWeight: 400
    lineHeight: 1.62
    letterSpacing: "-0.015em"
  body:
    fontFamily: "Radio Canada Big, -apple-system, BlinkMacSystemFont, Segoe UI, sans-serif"
    fontSize: "19px"
    fontWeight: 400
    lineHeight: 1.45
  label:
    fontFamily: "Radio Canada Big, -apple-system, BlinkMacSystemFont, Segoe UI, sans-serif"
    fontSize: "17px"
    fontWeight: 400
    lineHeight: 1.45
  command:
    fontFamily: "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    fontSize: "0.88em"
    fontWeight: 400
    lineHeight: 1.45
rounded:
  stadium: "999px"
  capture: "18px"
spacing:
  edge: "40px"
  edge-phone: "20px"
  column: "48px"
  block: "64px"
components:
  eye:
    backgroundColor: "{colors.glass}"
    textColor: "{colors.white}"
    rounded: "{rounded.stadium}"
    height: "clamp(400px, min(71svh, 44.4vw), 760px)"
  eye-hover:
    backgroundColor: "{colors.glass-hover}"
  install-panel:
    backgroundColor: "{colors.glass}"
    textColor: "{colors.white}"
    rounded: "{rounded.stadium}"
    padding: "44px 9.5%"
  install-eye:
    backgroundColor: "{colors.white}"
    textColor: "{colors.ink}"
    rounded: "{rounded.stadium}"
    height: "clamp(340px, 29vw, 420px)"
  link:
    textColor: "{colors.ink}"
  cost-bar:
    backgroundColor: "{colors.pill}"
    textColor: "{colors.ink}"
    rounded: "{rounded.stadium}"
  cost-bar-agent:
    backgroundColor: "{colors.glass}"
    textColor: "{colors.white}"
  capture:
    rounded: "{rounded.capture}"
---

# Design System: agent.rokartur.com

This file covers only the site in `site/`: the desktop app keeps its own tokens in `ade/`, the terminal UI keeps its own in `cli/`, and no rule here applies to them.

## Overview

**Creative North Star: "Two Eyes"**

Two tall near-black shapes, the eyes of agent's mark, stand on the first screen and follow your pointer. Each is a way to get agent: Desktop downloads the app, Terminal copies the install command.

The ground is white that falls into a grey tinted by one bot: Bea's orange at rest, then the colour of the last bot you pointed at. Every picture is a capture of the real app with example data in it.

The owner asked for the bots' colours, for interaction and for a cozy, smooth page. He rejected a childish look, motion that runs on its own, too much content, and yet another dark developer-tool page.

**Key Characteristics:**
- Grown up: a bot is a small figure beside its name, in the colour it has in the app.
- Cozy: a pale tint of one bot, which eases into the next.
- Attentive: every eye the page draws follows the pointer.
- Short: four parts (eyes, bots, plan, install), about 4000 px high at 1440 px wide.
- Light: white or pale from top to bottom.

## Colors

Ink, white and a few cool greys (OKLCH hue 286, chroma under 0.015), with the colour of one bot at a time.

### Primary
- **Ink** (#0b0b0d): text, the mark, the focus ring, the selection. The shadow of a capture is Ink at 10 to 45% opacity.

### Secondary
The five bots, in the colours of the app (`ade/web/src/bots-figures.ts`). `data-bot` on `<html>` puts one of them in `--bot`, and the change takes 0.7 s.
- **Bea** (#d2602a): orange, the colour of the page at rest.
- **Rex** (#2f6fe0): blue.
- **Moss** (#db3f86): pink.
- **Tilly** (#33803f): green.
- **Otto** (#7257e8): violet.

### Neutral
- **White** (#ffffff): the ground, and the main text on glass. At 55% it is the light behind a bot's sentence.
- **Shade** (#e4d1cf at rest): the tone that the ground falls to, 15% of `--bot` in the grey #e4e4ea.
- **Soft** (#55555e): the footer.
- **Pill** (#cfcfd8): the bars of the other products in the chart.
- **Glass** (#17171b): the near-black surface. It falls to Glass Deep (#050506) at the bottom, and starts from Glass Hover (#33333b) when the pointer is on an eye. It is solid: no blur, and nothing shows through.
- **On-glass** (#d6d6dc): the systems that are not picked in the install panel.

### Named Rules
**The One Bot Rule.** Outside a capture every colour belongs to a bot. A figure always has its own, and only one bot at a time tints the page: the ground and the shadow under glass are mixed from `--bot`, never from a fixed colour. Glass, text, the mark and the icons stay black, white and grey.

**The Glass Is Agent Rule.** Glass marks agent and the ways to get it: the two eyes, the install panel, and agent's own bar in the chart.

**The Light Ground Rule.** The ground is always light: no dark section, no dark theme.

## Typography

**Display and Body Font:** Radio Canada Big (`site/radio-canada-big.woff2`, 400 to 700), then the system sans.
**Command Font:** ui-monospace, then SFMono-Regular, Menlo, Consolas.

One family sets the page. It replaced Familjen Grotesk, whose t and l end in feet cut flat on the baseline: the owner read that as clipped text. The first headline and the prices are set tight (-0.03em), section headlines less (-0.02em). The names "Desktop" and "Terminal" are nearly open (-0.01em), because in this face "kt" joins at -0.03em.

### Hierarchy
- **Display** (600, 58 to 132 px, 0.96): the first headline. The size follows the width and the height of the window, so that it stays on the first screen. It breaks only at its own `<br>` (`white-space: nowrap`), because a 17 px Windows scrollbar pushed it to three lines.
- **Headline** (600, 46 to 78 px, 1.06): one for each section.
- **Title** (600, 26 px, 1.1): the systems in the install panel (21 px on a phone), and the prices in the chart.
- **Lead** (400, 22 to 30 px, 1.62): the paragraph beside a headline.
- **Body** (400, 19 px, 1.45, no wider than 30em): paragraphs. On a phone 17 px, under the first headline 21 px.
- **Label** (400, 17 px, 1.45): the footer. The nav is 18 px.
- **Command** (400, 0.88em): the name of a command in a sentence.

### Named Rules
**The Full Stop Rule.** A headline is one short sentence in sentence case with a full stop, on one or two lines. Text under a capture or the chart opens with a few bold words and a full stop (a plain `<b>`, 700), not with a heading of its own.

**The Typed Text Rule.** Monospace is only for what a person types: `agent` as the name of a command.

## Layout

Each section is as wide as the window. Its content is at most 1360 px wide, with at least 40 px on each side (`--edge`). The first screen fills the window (`100svh`), with the headline at the bottom left and the eyes on the right. Below it the content stands in two or three columns, 48 to 100 px apart.

Sections are 110 to 150 px apart, and the blocks in one 64 to 72 px. On a phone that is 84 to 120 px and 40 to 48 px.

Four widths change the page: 1080 px (in the install panel the eyes go under the systems, and the lead goes under its headline), 860 px (one column everywhere, the eyes under the headline), 760 px (a phone: 20 px on each side) and 520 px (the eyes fill the width).

## Elevation & Depth

Glass and captures lie above the ground and cast a shadow that falls straight down, wide and soft. Everything else is flat, the grey bars too.

**Shadow Vocabulary**
- **Lift** (`box-shadow: 0 26px 44px -14px color-mix(in oklab, color-mix(in oklab, var(--bot) 55%, var(--ink)) 60%, transparent)`): every glass shape. It is Ink with 55% of the bot.
- **Rim** (`box-shadow: inset 0 1px 1px rgb(255 255 255 / .22)`): light on the top edge of the eyes and the install panel, with Lift.
- **Window** (`box-shadow: 0 60px 90px -40px rgb(11 11 13 / .45), 0 8px 30px rgb(11 11 13 / .1)`): a capture as wide as the content.
- **Small Window** (`box-shadow: 0 40px 70px -34px rgb(11 11 13 / .42), 0 6px 24px rgb(11 11 13 / .1)`): a capture in one column.
- **Glow** (`box-shadow: 0 0 0 2.5px var(--bot), 0 0 34px 8px color-mix(in oklab, var(--bot) 50%, transparent)`): a ring and a light around the bot you point at, inside the capture (`.spot`).

### Named Rules
**The Seamless Ground Rule.** A section starts in the tone that the one above it ends in: White to Shade, Shade to White, White, White to Shade. No line or band parts them.

## Shapes

Nothing has a border: a ring means focus or, in a capture, the bot you point at. Icons are inline SVG on a 24 px grid: a 2 px line with round ends, no fill. The bots are the app's own figures (`ade/web/src/bots-figures.ts`), solid with white eyes.

### Named Rules
**The Stadium Rule.** Every surface the page draws is a stadium (999 px corners), like the eyes in the mark: upright for an eye and a bar, lying for the install panel. The light behind a sentence comes close to one (0.7em). A capture is the exception, with the 18 px corners of an app window, and so is the Glow in it (22%).

## Components

Every control has the same focus ring: 3 px, 5 px away from it, Ink on the ground and White in the install panel. Selected text is White on Ink, and on glass Ink on White. The page has no form, so there is no error or disabled style.

**The Answer Rule.** Motion only answers the visitor. The two eyes open once when the page loads (0.9 s), and after that nothing moves without a pointer, a tap or a click. With `prefers-reduced-motion` only the colours fade.

### Eyes
The signature (`.eye`), and the only large buttons. One length, `--h` (370 to 760 px, from the size of the window), sets them: Desktop is `--h` high and 0.45 of it wide, Terminal 0.94 high and 0.39 wide, the gap 0.17. Their text grows with them. At 800 px the first headline would push them 21 px past the right edge of the content.
- **Content:** a name in the Title style, and at the bottom an icon over the action. Nothing stands between them: the owner took out the systems and the command. When the page knows the visitor's system, it names it ("Download for Mac") and copies the command for it. The command stays in the button for a screen reader (`.unseen`).
- **Gaze:** an eye moves up to 14 px sideways and 12 px up or down towards the pointer, in 0.5 s. The eyes in the mark and in the bots turn the same way. A finger does not move them.
- **Hover and press:** the glass gets lighter in 0.3 s and the eye grows to 1.025. It shrinks to 0.97 while pressed, and blinks once after the click (0.42 s).
- **Copied:** the icon becomes a check and the label says "Copied" for 1.5 s. If the browser refuses the clipboard, the command is selected and the label says "Selected". A hidden status line says the same to a screen reader, for every copy button.

### Install Panel
The head of the mark: a lying glass shape (`.lid`) as wide as the content, with the headline and the systems (Mac, Windows, Linux) on the left and two White eyes on the right. They are the Eyes from the first screen, smaller and without a shadow, and they stay White under the pointer. In one column everything is centred, and on a phone the panel stands upright.
- **Systems:** radio buttons without a box. The visitor's own system is picked at the start, Mac when the page does not know it. A light (White at 15%) slides to the picked one in 0.55 s.
- **Pick:** both eyes blink once, and open with the download and the command of that system.

### Links and Actions
Outside the eyes an action is an underlined word, not a box: a 1 px line 0.18em below it, 2 px under the pointer. On the ground it keeps the colour and the weight of the text around it. A link to a place on the page scrolls there smoothly.

### Navigation
The mark, 26 px high, with `agent` beside it (600, 25 px, -0.02em), and two links on the right that are underlined only under the pointer. It scrolls away with the page, and is the same on a phone.

### Inline Bot
A figure 1.25em high in the bot's colour and a name at 600, kept on one line, in a sentence that says what that bot does now (`.cast`). The bots appear nowhere else outside a capture.
- **Pointed at or tapped:** the page takes the bot's colour and its sentence gets a light behind it. The figure grows to 1.22, tilts by 5 degrees and blinks, and the Glow moves to that bot in the capture.
- **After that:** the light and the Glow go out when the mouse leaves, and the colour stays. A tapped bot stays lit until the next one.

### Cost Chart
Upright bars from zero, their height in proportion to the cost (`.cost`). The price stands at the top of the bar, the name under it. agent's bar is glass with Lift and its name is 600, the others are Pill.

### Captures
Pictures of the app, exported at 2x or more, as wide as the content (`.app`) or one column of it (`.accounts`). A phone loads narrower captures of its own, so that the words in them can be read. For the Glow the CSS has the place of each bot in the wide and in the phone capture (`--left`, `--top`): a new capture needs new numbers.

## Do's and Don'ts

### Do:
- **Do** keep text in the pairs the page uses: Ink or Soft on the ground, Ink on Pill, White or On-glass on glass, Ink on the White eyes of the install panel. The weakest of them, Soft on the Shade of Tilly, is 4.89:1.
- **Do** set `text-wrap: balance` on section headlines and `pretty` on paragraphs.
- **Do** say in the caption or the alt text that the data in a capture is an example.

### Don't:
- **Don't** put text in a card or a box. It stands on the ground or on glass, and only a bot's sentence can have a light behind it.
- **Don't** centre a headline on the ground or open with a picture of a dark terminal. Centred text is for glass and the chart.
- **Don't** add a framework, a build step or a request to another host. The page is one HTML file (`site/index.html`) with its font and its pictures beside it.
