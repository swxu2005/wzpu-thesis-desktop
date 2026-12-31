const SUPPORTED_TYPES = new Set(["M", "C", "N", "J", "D", "R", "S", "P"]);

export function parseReferenceLines(value, createId) {
  const references = [];
  const errors = [];
  value.split(/\n+/).map(line => line.trim()).filter(Boolean).forEach((line, index) => {
    try {
      references.push(parseReference(line, createId));
    } catch (error) {
      errors.push(`第 ${index + 1} 行：${error.message}`);
    }
  });
  return { references, errors };
}

export function parseReference(value, createId) {
  const cleaned = value
    .replace(/^\s*\[\d+]\s*/, "")
    .replace(/\s*(?:[.。]\s*)?(?:DOI\s*[:：]\s*\S+|https?:\/\/\S+)\.?/gi, "")
    .trim();
  const match = cleaned.match(/^(.+?)\.\s*(.+?)\[([A-Za-z]+)(?:\/[A-Za-z]+)?\]\.\s*(.+)$/);
  if (!match) throw new Error("无法识别作者、题名或文献类型");

  const [, authorText, title, rawType, publicationText] = match;
  const type = rawType.toUpperCase();
  if (!SUPPORTED_TYPES.has(type)) throw new Error(`暂不支持文献类型 ${type}`);
  const authors = authorText.split(/[,，;；]/).map(author => author.trim()).filter(Boolean);
  if (!authors.length || !title.trim()) throw new Error("作者或题名不能为空");

  const reference = {
    id: createId(), type, authors, title: title.trim(), source: null, place: null,
    publisher: null, year: null, volume: null, issue: null, pages: null
  };
  if (type === "J") parseJournalPublication(publicationText, reference);
  else parseBookLikePublication(publicationText, reference);
  return reference;
}

function stripAccessDate(value) {
  let accessYear = null;
  const text = value
    .replace(/\[(\d{4})(?:-\d{1,2}){1,2}\]/g, (_full, year) => {
      accessYear = Number(year);
      return "";
    })
    .replace(/[.。]\s*$/, "")
    .trim();
  return { text, accessYear };
}

function parseJournalPublication(value, reference) {
  const { text: cleaned, accessYear } = stripAccessDate(value);
  const match = cleaned.match(/^(.*)[,，]\s*(\d{4})(.*)$/);
  if (!match) {
    if (accessYear !== null) {
      const onlineMatch = cleaned.match(/^(.+?)(?:[,，:：]\s*(.+))?$/);
      if (onlineMatch && onlineMatch[1].trim()) {
        reference.source = onlineMatch[1].trim();
        reference.year = accessYear;
        reference.pages = emptyToNull(onlineMatch[2]?.replace(/[.。]\s*$/, ""));
        return;
      }
    }
    throw new Error("无法识别期刊名和年份");
  }
  reference.source = match[1].trim();
  reference.year = Number(match[2]);

  const details = match[3].replace(/^\s*[,，]\s*/, "").trim();
  if (!details) return;
  const detailMatch = details.match(/^(?:([^()（）:：,，]+?)\s*)?(?:[（(]([^）)]+)[）)])?(?:\s*[:：]\s*(.+))?$/);
  if (!detailMatch) throw new Error("无法识别卷、期或页码");
  reference.volume = emptyToNull(detailMatch[1]);
  reference.issue = emptyToNull(detailMatch[2]);
  reference.pages = emptyToNull(detailMatch[3]?.replace(/[.。]\s*$/, ""));
}

function parseBookLikePublication(value, reference) {
  const { text: cleaned } = stripAccessDate(value);
  const match = cleaned.match(/^(?:(.*?)[：:]\s*)?(.+?)[,，]\s*(\d{4})(?:\s*[:：]\s*(.+))?$/);
  if (!match) throw new Error("无法识别出版信息和年份");
  reference.place = emptyToNull(match[1]);
  reference.publisher = emptyToNull(match[2]);
  reference.year = Number(match[3]);
  reference.pages = emptyToNull(match[4]);
}

function emptyToNull(value) {
  return value?.trim() || null;
}

export function formatReference(reference) {
  let value = `${reference.authors.join(", ")}. ${reference.title}[${reference.type}].`;
  if (reference.type === "J") {
    if (reference.source) value += ` ${reference.source}`;
    if (reference.year) value += `, ${reference.year}`;
    if (reference.volume) value += `, ${reference.volume}`;
    if (reference.issue) value += ` (${reference.issue})`;
    if (reference.pages) value += `: ${reference.pages}`;
  } else {
    if (reference.place) value += ` ${reference.place}:`;
    if (reference.publisher) value += ` ${reference.publisher}`;
    if (reference.year) value += `, ${reference.year}`;
    if (reference.pages) value += `: ${reference.pages}`;
  }
  return `${value}.`.replace(/\.\.$/, ".");
}
