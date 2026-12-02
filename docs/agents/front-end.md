# Front-end changes

When a change touches what a page looks like, such as the Dashboard, the
Admin wants proof that it renders well before reviewing it.

Take two screenshots of the changed page once it runs: one at desktop width
and one at phone width (375 px). Send both to the Admin with the reply that
links the pull request.

## The Discord farm picture

To see the picture the dashboard posts on Discord, let the render test write
it to a file of your choice:

```bash
FARM_POST_PNG=/path/to/discord.png cargo test -p dashboard the_board_renders_into_a_png_with_its_figures
```

## Temporary changes

Never patch a tracked file just to look at something, and never back a file up
with `cp` and delete the copy with `rm`: the removal trips Claude Code's
safety check and stops the run. If a tracked file must change for a moment,
put it back with `git restore <file>`. Keep temporary files in the session's
scratchpad, never next to or above the repository.
