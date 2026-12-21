# Playground

A plain page that runs the engine in the browser: a small sheet whose cells
take numbers, text and formulas. It is published on GitHub Pages by
`.github/workflows/pages.yml`.

To run it locally:

```sh
(cd js && pnpm install && pnpm build)
ln -s ../js/dist playground/dist
python3 -m http.server -d playground
```
