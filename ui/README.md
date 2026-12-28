# local-ride UI

Svelte 5 + Vite + TypeScript frontend for local-ride (implementation-plan §2).
The Tauri shell (`src-tauri/`, §11 task 5) loads this build.

```sh
npm install
npm run dev        # vite dev server
npm run lint       # eslint
npm run test:run   # vitest (unit tests; CI runs this)
npm run build      # production build → dist/
```

Conventions (implementation-plan §1): the engine speaks metres and metres per
second; the UI converts to km/h and km at the edges — see `src/lib/format.ts`.
No step may touch a live map service; tests use fixture sources.