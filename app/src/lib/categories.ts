// How each rule category looks on the overview cards.
// Monograms instead of brand logos: Cachevane is not affiliated with these projects.

export interface CategoryLook {
  name: string;
  mono: string;
  color: string;
}

export const CATEGORIES: CategoryLook[] = [
  { name: "Node.js", mono: "JS", color: "#5fa04e" },
  { name: "Python", mono: "Py", color: "#e5b93b" },
  { name: "PHP", mono: "php", color: "#8892bf" },
  { name: "Rust", mono: "Rs", color: "#dea584" },
  { name: "JVM", mono: "Jv", color: "#e76f00" },
  { name: ".NET", mono: ".N", color: "#9b6cf0" },
  { name: "Go", mono: "Go", color: "#00add8" },
  { name: "Mobile", mono: "Mb", color: "#3ddc84" },
  { name: "Editors", mono: "Ed", color: "#3b82f6" },
  { name: "AI Tools", mono: "AI", color: "#c084fc" },
  { name: "Containers", mono: "Ct", color: "#2496ed" },
  { name: "System", mono: "Sy", color: "#94a3b8" },
];

const FALLBACK: Omit<CategoryLook, "name"> = { mono: "··", color: "#94a3b8" };

/** Looks for a category name; unknown names (from user rules) get a neutral look. */
export function lookOf(name: string): CategoryLook {
  return CATEGORIES.find((c) => c.name === name) ?? { name, ...FALLBACK };
}
