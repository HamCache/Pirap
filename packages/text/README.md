# text

The words of Pirap in every language, with dates and numbers.

- `languages/<code>.json` holds one language. `en.json` is the source, and the build fails when another language lacks a key, has an unknown one, or uses other placeholders.
- `build.rs` turns the files into `Msg`, with one variant for each key.
- The build marks the ends of Thai words, so that a line breaks between words. Take the marks out with `without_word_ends` before a text leaves the screen.
- `WordEnds` marks the words of a text that is only known at run time, such as Markdown of the user. It uses the small learned model alone, which adds about 0.3 MB to the app. The dictionary adds 1 MB and cuts inside words that it does not know.
