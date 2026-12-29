// Copy the skills that come with the app (ADR 0161) out of a checkout of
// https://github.com/Zander-Enterprises/zans-skills.
//
// Usage: node scripts/update-skills.mjs <path to the checkout>

import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const checkout = process.argv[2];
if (checkout === undefined || !existsSync(join(checkout, '.claude-plugin/plugin.json'))) {
	console.error('usage: update-skills.mjs <checkout of zans-skills>');
	process.exit(2);
}
const target = join(dirname(dirname(fileURLToPath(import.meta.url))), 'crates/moon-coder/skills');

/** Every folder below `folder` that holds a skill. */
function skillsIn(folder) {
	if (existsSync(join(folder, 'SKILL.md'))) {
		return [folder];
	}
	return readdirSync(folder, { withFileTypes: true })
		.filter((entry) => entry.isDirectory() && !entry.name.startsWith('.'))
		.flatMap((entry) => skillsIn(join(folder, entry.name)));
}

const skills = skillsIn(checkout);
const names = skills.map((skill) => basename(skill));
if (new Set(names).size !== names.length) {
	throw new Error('two skills have the same name');
}
rmSync(target, { recursive: true, force: true });
mkdirSync(target, { recursive: true });
for (const skill of skills) {
	cpSync(skill, join(target, basename(skill)), {
		recursive: true,
		filter: (path) => path === skill || !basename(path).startsWith('.'),
	});
}
cpSync(join(checkout, 'LICENSE'), join(target, 'LICENSE'));
const commit = execFileSync('git', ['rev-parse', 'HEAD'], { cwd: checkout, encoding: 'utf8' }).trim();
writeFileSync(
	join(target, 'README.md'),
	`# Skills that come with the app

Copied from [zans-skills](https://github.com/Zander-Enterprises/zans-skills) at commit \`${commit}\` by \`scripts/update-skills.mjs\`. Don't edit them here.

The collection is under the Mozilla Public License 2.0 (\`LICENSE\`). Skills by other authors keep their own licenses, in their folders.
`,
);
console.log(`Copied ${skills.length} skills at ${commit.slice(0, 10)}`);
