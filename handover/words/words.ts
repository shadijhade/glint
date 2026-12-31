// The nine word maps of the script as one JSON: language -> sentence -> text, or its forms by count.
const AT = "studio/words";
const CODES: [string, string][] = [["ar", "ar"], ["de", "de"], ["es", "es"], ["he", "he"], ["pl", "pl"], ["pt-BR", "ptBR"], ["ru", "ru"], ["tr", "tr"], ["zh-CN", "zhCN"]];
const all: Record<string, unknown> = {};
for (const [code, name] of CODES) all[code] = (await import(`${AT}/${code}.ts`))[name];
console.log(JSON.stringify(all));
