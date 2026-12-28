import { main } from './tests/run.mjs';

process.exitCode = (await main(process.argv.slice(2))) ? 1 : 0;
