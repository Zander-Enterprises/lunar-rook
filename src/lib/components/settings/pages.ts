// The settings sections, basic first. Each group is set apart in the list.
export const PAGE_GROUPS = [
	['General', 'Appearance & editor'],
	['Models', 'Jobs', 'Accounts'],
	['Instructions', 'Memory', 'Skills', 'Tools', 'Advanced'],
] as const;

export type SettingsPage = (typeof PAGE_GROUPS)[number][number];
