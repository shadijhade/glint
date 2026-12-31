import { dice, hashOf } from "studio/making/chance.ts";
import {
    added,
    after,
    anew,
    before,
    begun,
    type Change,
    comesFrom,
    firstIn,
    hereIn,
    keeping,
    type Moment,
    wentTo,
    withHere,
} from "studio/making/history.ts";
import { plain } from "studio/making/theme.ts";

const change = (label: string, at: number, joins?: string): Change => {
    return { theme: plain(label), isDark: false, label, at, joins };
};

/** A moment as it is kept, with its keys in one order: a script has them in the order in which they came. */
const ORDER = ["theme", "glint", "version", "name", "isDark", "label", "at", "joins", "from", "id", "isKept", "onward"];
const written = (moment: Moment) => JSON.stringify(moment, ORDER);

const KINDS = [undefined, "turn", "light"];
const throws = dice(5);
let at = 0;
let history = begun(change("First", at));
for (let step = 0; step < 1500; step += 1) {
    const most = history.moments.reduce((most, { id }) => Math.max(most, id), 0);
    // The id of a moment, or one that no moment has.
    const any = () => throws.whole(0, most + 1);
    const what = throws.whole(0, 9);
    at += throws.one([10, 100, 1000, 2000]);
    const label = `Step ${step}`;
    if (what <= 3) history = added(history, change(label, at, throws.one(KINDS)));
    else if (what === 4) history = anew(history, change(label, at, throws.one(KINDS)));
    else if (what <= 6) history = wentTo(history, any());
    else if (what === 7) {
        const id = any();
        history = keeping(history, id, throws.does(0.7));
    } else if (what === 8) history = withHere(history, { isDark: throws.does(0.5), joins: throws.one(KINDS) });
    else {
        const back = before(history);
        if (back) history = wentTo(history, back.id);
    }
    const asked = any();
    const all = history.moments.map(written);
    const bytes = history.moments.reduce((sum, moment) => {
        return sum + new TextEncoder().encode(JSON.stringify(moment)).length;
    }, 0);
    const [here, first] = [hereIn(history).id, firstIn(history).id];
    const [back, on] = [before(history)?.id ?? "none", after(history)?.id ?? "none"];
    const [count, comes] = [history.moments.length, comesFrom(history, asked)];
    console.log(
        `${what} ${history.here} ${count} ${here} ${first} ${back} ${on} ${asked} ${comes} ${bytes} ${hashOf(all.join("\n"))}`,
    );
    // Now and then all of it, as it is kept: with the keys of each moment in the order in which they came.
    if (step % 300 === 7) console.log(JSON.stringify(history.moments));
}
