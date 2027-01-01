# text

The words of Pirap in every language, with dates and numbers.

- `languages/<code>.json` holds one language. `en.json` is the source, and the build fails when another language lacks a key, has an unknown one, or uses other placeholders.
- `build.rs` turns the files into `Msg`, with one variant for each key.
- The build marks the ends of Thai words, so that a line breaks between words. Take the marks out with `without_word_ends` before a text leaves the screen.
