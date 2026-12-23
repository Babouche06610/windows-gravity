<div align="center">

# Gravity: your Windows windows fall down

**One shortcut and your whole desktop collapses. One more and nothing ever happened.**

<img src="assets/demo.gif" alt="Windows fall, bounce into corners, run from the mouse, follow it in a line and orbit it, then go back where they were" width="800" />

[**⬇ Download gravity.exe**](https://github.com/Babouche06610/windows-gravity/releases/latest/download/gravity.exe) · Windows 10 and 11 · about 293 KB, nothing to install

[Discord](https://discord.gg/krqDb83zG6) · [Support the studio](https://buymeacoffee.com/box2studio)

</div>

Newton had an apple. You have 14 browser windows.

Press **Ctrl + Alt + G** and they all drop, bounce and pile up at the bottom of your screen. They are your real windows, not a screenshot. You can grab your spreadsheet by the title bar and throw it at your emails.

Press it again and everything floats back exactly where it was. Your boss saw nothing.

## Five terrible ways to manage your windows

| Mode | What happens to your desktop |
| :-- | :-- |
| 🍎 **Gravity** | Everything falls. The arrows choose which way is down, because why not |
| 📀 **Corner** | The old DVD player logo, except it is your work. Gravity tells you when one hits the corner perfectly |
| 🙈 **Shy** | Your windows are scared of your mouse. Chase one for five seconds and it gives up |
| 🦆 **Ducklings** | They follow your mouse in a line, with little hops. You are a parent now |
| 🕳️ **Black hole** | They orbit your mouse. Kick, and it spits them all out |

## The controls of chaos

| Shortcut | What it does |
| :-- | :-- |
| `Ctrl + Alt + G` | Start the disaster / undo the disaster |
| `Ctrl + Alt + Page Down` | Next bad idea (`Page Up` for the previous one) |
| `Ctrl + Alt + Space` | Kick everything |
| `Ctrl + Alt + arrows` | Change which way is down |
| `Ctrl + Alt + End` | Put everything back and quit |

There is also an icon next to the clock: double-click to start, right-click for the menu. If `Ctrl + Alt + G` types a character on your keyboard, Gravity uses `Ctrl + Alt + Home` instead.

## Questions you should ask

**Will it break my work?**
It only moves and shrinks windows for a while, then gives them back their place and size. It never touches what is inside them. If you kill it from the Task Manager, though, it cannot tidy up behind itself.

**Why does Windows say "unknown publisher"?**
Because the exe is not signed. GitHub builds it from the code on this page, and you can read that code or build it yourself.

**Does it spy on me?**
No internet access, no ads, no data collected. It sleeps until you press the shortcut.

**Does it work on everything?**
Full screen games, minimized windows and programs run as administrator are left alone.

**Is it useful?**
No.

## Build it yourself

With [Rust](https://rustup.rs) installed:

```
cargo build --release
```

The physics (`src/physics.rs` and `src/physics/modes.rs`) is plain Rust with tests. `src/app.rs` talks to Windows. The animation above is drawn from the real engine by `examples/simulate.rs`.

## Got a worse idea?

A mode is one function that moves rectangles. [Tell us your silliest one](https://github.com/Babouche06610/windows-gravity/issues/new), or send the code. If it made you smile, a ⭐ helps other people lose their afternoon too.

---

**The BOX² Studio team:** Babouche (founder, lead developer) · killian.maro (co-lead developer) · slimecarlate (CMO) · SirMacFrog (designer) · lilayo (administrator)

Made by [BOX² Studio](https://github.com/Babouche06610) · MIT license
