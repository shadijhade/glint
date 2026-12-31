import { OPTIONS } from "studio/making/options.ts";
for (const [key, option] of Object.entries(OPTIONS)) {
    console.log([key, option.part, (option.of ?? []).join(" "), String(option.usual), option.isLevel ?? false, option.hasSides ?? false].join("|"));
}
