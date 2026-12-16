import cargo from '../../../Cargo.toml?raw';
import pkg from '../../package.json';

// The CLI version comes from Cargo.toml and the site version from docs/package.json,
// so the footer always names the build it came from.
export const cliVersion = cargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? '';
export const siteVersion: string = pkg.version;
export const repo = 'https://github.com/suenot/aicommit';
