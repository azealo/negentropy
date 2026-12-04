This codebase runs inside the Tauri native desktop window for the local app and compiles directly into static web files for the cloud platform.

- **Core UI Framework:** `svelte`

- **Build Tool & Bundler:** `vite`, `@sveltejs/vite-plugin-svelte`

- **Routing:** `@tanstack/svelte-router` or `svelte-spa-router`(type-safe client-side routing)

- **Styling & UI Components:** `tailwindcss`, `bits-ui` (headless accessible primitives), `shadcn-svelte`

- **State & Async Data:** `@tanstack/svelte-query`(server state management and polling), Svelte native Stores/Runes (lightweight client state for UI toggles—no extra library needed)

- **Form Management & Validation:** `felte` or `sveltekit-superforms`, `zod` (schema validation)

- **Real-time Logs & Live Terminal:** `@xterm/xterm`, `@xterm/addon-fit`, `@xterm/addon-web-links` (renders PXE installation logs and shell streams)

- **Icons & Data Visualization:** `lucide-svelte`, `layerchart` or `@unovis/svelte` (fleet status charts and active node graphs)