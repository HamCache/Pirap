# themes

The look of Pirap: colours, gradients and fonts, light and dark.

- `tokens.rs` holds the colours that screens and components use. Take a colour from `tokens(cx)`, never write one in a screen.
- `backdrop.rs` paints the gradients, and `rim.rs` the lit edge of a panel. Each holds the colours of its own gradient.
- `wear` puts a scheme on the whole app.
