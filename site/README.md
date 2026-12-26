# glint.rafd.tech

Glint's website: an [Astro](https://astro.build/) project of its own, with GSAP and Lenis for the motion and a
hand-written WebGL2 field (`src/scripts/field.ts`). It is published as the Cloudflare Worker `glint-site`: static
files, and a few lines of script (`worker.js`) that answer requests for a part of a clip, which Safari needs to play
one.

```
npm install
npm run dev       # http://localhost:4321
npm run preview   # the built site in the Workers runtime, with its headers, on port 8787
npm run deploy    # builds and publishes it
```

`npm run site` at the root of the repository starts the dev server too.

- The words and the numbers are in `src/content/site.ts`. Every time and count there is the README's.
- The screenshots come from `../screenshots`, and the build makes them into AVIF and WebP.
- The clip is the README's `screenshots/demo.avif` as a video: `public/media/glint-1.0-2-av1.mp4`,
  `glint-1.0-2.mp4` for browsers without AV1, and `glint-1.0-2.webp` is its poster. A new cut gets a new name, because
  browsers keep `/media` for a day.
- The search demo searches `public/data/names.txt`, about 9,500 names of files that come with Windows.

A release changes nothing here. The page asks GitHub for the latest version and the installer's size, and its links
point at the latest release. Publish it again when its words, numbers or pictures change.
