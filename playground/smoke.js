const lib = require("./pkg/isis_report_lib.js");
const payload = JSON.stringify({ meta: { title: "T", locale: "pt-BR" }, layout: { a: { label: "A" } }, data: [{ a: 1 }] });
console.log("html bytes:", lib.renderHtml(payload).length);
console.log("csv:", JSON.stringify(lib.generateCsv(payload, ",", false).slice(0, 40)));
console.log("markdown:", JSON.stringify(lib.generateMarkdown(payload).split("\n")[0]));
console.log("json:", lib.generateJson(payload).includes('"title": "T"'));
console.log("jsonl:", lib.generateJsonl(payload).startsWith('{"meta": {'));
console.log("xlsx bytes:", lib.generateXlsx(payload).length);
console.log("schema:", lib.payloadSchema().includes("ReportPayload"));
