import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";

export default {
  // Lets .svelte files use TypeScript.
  preprocess: vitePreprocess(),
};
