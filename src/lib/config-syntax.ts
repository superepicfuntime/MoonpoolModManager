export type ConfigToken = { text: string; kind: "plain" | "key" | "string" | "number" | "boolean" | "comment" | "section" | "punctuation" }

export function configTokens(path: string, text: string): ConfigToken[] {
  const extension = path.split(/[./\\]/).pop()?.toLowerCase() ?? ""
  const format = ["ini", "cfg", "conf", "config", "txt"].includes(extension) ? "ini" : ["yaml", "yml"].includes(extension) ? "yaml" : ["json", "jsonc", "toml", "xml"].includes(extension) ? extension : "plain"
  const tokens: ConfigToken[] = []
  let xmlComment = false
  const add = (value: string, kind: ConfigToken["kind"] = "plain") => { if (value) tokens.push({ text: value, kind }) }
  for (const [index, line] of text.split("\n").entries()) {
    if (index) add("\n")
    if (format === "plain") { add(line); continue }
    if (format === "xml") {
      let position = 0
      while (position < line.length) {
        if (xmlComment) {
          const end = line.indexOf("-->", position)
          if (end < 0) { add(line.slice(position), "comment"); break }
          add(line.slice(position, end + 3), "comment"); position = end + 3; xmlComment = false
        } else if (line.startsWith("<!--", position)) {
          xmlComment = true; add("<!--", "comment"); position += 4
        } else if (line[position] === "<") {
          const end = line.indexOf(">", position)
          if (end < 0) { add(line.slice(position), "punctuation"); break }
          add(line.slice(position, end + 1), "section"); position = end + 1
        } else {
          const end = line.indexOf("<", position)
          if (end < 0) { add(line.slice(position)); break }
          add(line.slice(position, end)); position = end
        }
      }
      continue
    }
    if ((format === "ini" || format === "toml") && /^\s*\[.*\]\s*(?:[#;].*)?$/.test(line)) {
      const section = line.match(/^(\s*)(\[.*?\])(\s*)(.*)$/)!
      add(section[1]); add(section[2], "section"); add(section[3]); add(section[4], section[4] ? "comment" : "plain"); continue
    }
    let remaining = line
    if (format === "ini" || format === "yaml" || format === "toml") {
      const key = remaining.match(/^(\s*(?:-\s+)?)([^\s#;:=][^:=]*?)(\s*[:=])/)
      if (key) { add(key[1]); add(key[2], "key"); add(key[3], "punctuation"); remaining = remaining.slice(key[0].length) }
    }
    const pattern = format === "ini" ? /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|(?:^|\s)(?:[#;].*)|[{}[\],:=]|(?:\b(?:true|false|on|off|yes|no|null)\b)|(?:-?\b\d+(?:\.\d+)?(?:[eE][+-]?\d+)?\b)/g
      : format === "toml" || format === "yaml" ? /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|(?:^|\s)#.*|[{}[\],:=]|(?:\b(?:true|false|on|off|yes|no|null)\b)|(?:-?\b\d+(?:\.\d+)?(?:[eE][+-]?\d+)?\b)/g
      : format === "jsonc" ? /"(?:\\.|[^"\\])*"(?=\s*:)|"(?:\\.|[^"\\])*"|\/\/.*|[{}[\],:]|\b(?:true|false|null)\b|-?\b\d+(?:\.\d+)?(?:[eE][+-]?\d+)?\b/g
      : /"(?:\\.|[^"\\])*"(?=\s*:)|"(?:\\.|[^"\\])*"|[{}[\],:]|\b(?:true|false|null)\b|-?\b\d+(?:\.\d+)?(?:[eE][+-]?\d+)?\b/g
    let position = 0
    for (const match of remaining.matchAll(pattern)) {
      const start = match.index
      add(remaining.slice(position, start))
      const value = match[0]
      if (/^\s*[#;]/.test(value) || value.startsWith("//")) { const whitespace = value.match(/^\s*/)?.[0] ?? ""; add(whitespace); add(value.slice(whitespace.length), "comment") }
      else if (value.startsWith('"') || value.startsWith("'")) add(value, format.startsWith("json") && /^\s*:/.test(remaining.slice(start + value.length)) ? "key" : "string")
      else if (/^[{}[\],:=]$/.test(value)) add(value, "punctuation")
      else if (/^(true|false|on|off|yes|no|null)$/i.test(value)) add(value, "boolean")
      else add(value, "number")
      position = start + value.length
    }
    add(remaining.slice(position))
  }
  return tokens
}
