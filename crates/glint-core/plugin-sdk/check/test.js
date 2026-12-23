// What the tests of a plugin have as `node:test`. They run one after another, once all of them are there (`tests.js`).

/** For how many milliseconds a test can go on. */
const LONGEST = 60_000;

const tests = [];
/** The names of the groups around the test that is being added. */
const groups = [];

/** Adds a test. It fails when `does` throws, or ends in an error. */
export function test(name, does) {
    tests.push({ name: [...groups, name].join(": "), does });
}

/** Adds the tests that `adds` adds, under a `name` that they have in common. */
export function describe(name, adds) {
    groups.push(name);
    adds();
    groups.pop();
}

export { test as it, test as default };

/** Runs all tests, and has `say` tell how each of them ended: `error` is why it failed. */
export async function runAll(say) {
    for (const { name, does } of tests) {
        const { promise: late, reject } = Promise.withResolvers();
        const timer = setTimeout(() => reject(new Error("It doesn't come to an end")), LONGEST);
        try {
            await Promise.race([(async () => does())(), late]);
            say({ name });
        } catch (error) {
            say({ name, error });
        } finally {
            clearTimeout(timer);
        }
    }
}
