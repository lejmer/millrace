const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

// LSP deltas and JS string offsets both count UTF-16 code units.
function decode(text, data, legend) {
    const lines = text.split(/\r?\n/);
    const roles = new Map();
    let line = 0;
    let column = 0;

    assert.equal(data.length % 5, 0);

    for (let i = 0; i < data.length; i += 5) {
        line += data[i];
        column = (data[i] ? 0 : column) + data[i + 1];
        const word = lines[line].slice(column, column + data[i + 2]);
        const kind = legend.tokenTypes[data[i + 3]];

        assert.ok(kind, word);

        if (!roles.has(word)) {
            roles.set(word, []);
        }

        roles.get(word).push(kind);
    }

    return (word, ...expected) => assert.deepEqual(roles.get(word), expected, word);
}

async function checkHighlighting(connection, legend, root, uri) {
    async function open(file, text = fs.readFileSync(file, "utf8")) {
        const textDocument = { uri: uri(file) };

        await connection.sendNotification("textDocument/didOpen", {
            textDocument: { ...textDocument, version: 1, text },
        });

        const { data } = await connection.sendRequest("textDocument/semanticTokens/full", { textDocument });
        return decode(text, data, legend);
    }

    const economy = await open(path.join(root, "sundvik", "sundvik.mr"));
    economy("Sundvik", "type");
    economy("Shareholder", "type");
    economy("Bank", "type", "type");

    const directory = path.join(root, "other", "north");
    fs.cpSync("examples/north", directory, {
        recursive: true,
        filter: file => fs.statSync(file).isDirectory() || file.endsWith(".mr"),
    });

    const markets = await open(path.join(directory, "markets.mr"));
    markets("dataset", "keyword");
    markets("mapping", "keyword");
    markets("Close", "type", "type");
    markets("Closes", "type", "type");
    markets("Price", "type");
    markets("time", "namespace", "keyword");

    const north = await open(path.join(directory, "north.mr"));
    north("Call", "type");
    north("Closes", "type");
    north("via", "keyword");
    north("data", "keyword", "keyword", "keyword");
    north("sample", "keyword", "keyword", "keyword", "keyword");
    north("origin", "keyword");

    const history = await open(
        path.join(root, "other", "history.mr"),
        fs.readFileSync("docs/language/examples/history.mr", "utf8"),
    );
    history("dataset", "keyword", "keyword", "keyword");
    history("T", "type", "type");
    history("D", "type", "type", "type");
    history("shared", "function");

    const roles = await open(path.join(root, "other", "roles.mr"), `module roles;

using std.time;

type Row
{
    value: real;
}

dataset Events: Row
{
    key key: int;
    time time: Instant;
    available available: Instant;
    revision revision: int;
}

func echo(int: int) -> int
    = int;

func named(origin: bool) -> bool
    = origin;

model Signal
{
    in data: matrix<real, 2, 2>;
    in sample: vector<complex, 2>;

    out price: rational = 1;
}

scenario Trial
{
    model signal: Signal;
}
`.replaceAll("\n", "\r\n"));

    roles("time", "namespace", "keyword", "property");

    for (const word of ["key", "available", "revision"]) {
        roles(word, "keyword", "property");
    }

    roles("int", "keyword", "keyword", "parameter", "keyword", "keyword", "parameter");
    roles("origin", "parameter", "parameter");
    roles("bool", "keyword", "keyword");
    roles("real", "keyword", "keyword");
    roles("matrix", "keyword");
    roles("vector", "keyword");
    roles("complex", "keyword");
    roles("rational", "keyword");
    roles("data", "parameter");
    roles("sample", "parameter");
    roles("Signal", "type", "type");
    roles("signal", "variable");

    const collision = path.join(root, "other", "collision.mr");
    const source = `module collision;

using std.time.calendar;

type Reading
{
    price: int;
}

func price(value: int) -> int
    = value;

func make(price: int) -> Reading
    = Reading { price = price };

func total(reading: Reading) -> int
    = price(value = reading.price);

func day_of(pos instant: DateTime) -> int
    = instant.date.day;
`;
    const collisionRoles = await open(collision, source);

    collisionRoles("price", "property", "function", "parameter", "property", "parameter", "function", "property");
    collisionRoles("date", "property");
    collisionRoles("day", "property");

    const textDocument = { uri: uri(collision) };
    const lines = source.split("\n");
    const at = (phrase, word) => {
        const line = lines.findIndex(text => text.includes(phrase));
        return { line, character: lines[line].indexOf(phrase) + phrase.indexOf(word) };
    };
    const field = at("    price: int;", "price");
    const access = at("reading.price", "price");
    const label = at("price = price", "price");

    for (const position of [access, label]) {
        const location = await connection.sendRequest("textDocument/definition", { textDocument, position });
        assert.deepEqual(location.range.start, field);
    }

    const references = await connection.sendRequest("textDocument/references", {
        textDocument,
        position: field,
        context: { includeDeclaration: false },
    });

    assert.deepEqual(references.map(location => location.range.start), [label, access]);

    for (const word of ["date", "day"]) {
        const location = await connection.sendRequest("textDocument/definition", {
            textDocument,
            position: at("instant.date.day", word),
        });

        assert.equal(location.uri, "millrace:/std/time/calendar.mr");
        const calendar = await connection.sendRequest("millrace/library", { uri: location.uri });
        const line = calendar.split(/\r?\n/)[location.range.start.line];
        assert.ok(line.trimStart().startsWith(`${word}:`), line);
    }
}

module.exports = { checkHighlighting };
