// Einstellungen des Dateifensters (Einstellungen › Allgemein › Dateien, Konfigurationsdatei und Sesam-Verwaltung:
// files.archiveFormat, files.archiveLevel, files.extract, files.showFree; src-tauri/src/policy.rs).
export type ArchiveFormat = "zip" | "tar.gz" | "tar.xz" | "tar.bz2" | "tar.zst" | "tar" | "7z";
export type ArchiveLevel = "fast" | "normal" | "best";
/** auto = wie der Finder (ein Ordner oben: direkt, sonst in einen neuen Ordner), folder = immer neuer Ordner, here = hierhin. */
export type ExtractMode = "auto" | "folder" | "here";

export interface FilesSettings {
  archiveFormat: ArchiveFormat;
  archiveLevel: ArchiveLevel;
  extract: ExtractMode;
  showFree: boolean;
}

export const FILES_KEY = "sesam.files";
const DEFAULTS: FilesSettings = { archiveFormat: "zip", archiveLevel: "normal", extract: "auto", showFree: true };

export function filesSettings(): FilesSettings {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(FILES_KEY) ?? "{}") };
  } catch {
    return { ...DEFAULTS };
  }
}

export const saveFilesSettings = (v: Partial<FilesSettings>) => localStorage.setItem(FILES_KEY, JSON.stringify({ ...filesSettings(), ...v }));

/** Formate mit Beschriftung; `rust` = geht auch ohne Werkzeuge des Systems (iPad/iPhone, lokal überall). */
export const FORMATS: { value: ArchiveFormat; label: string; ext: string; rust: boolean }[] = [
  { value: "zip", label: "ZIP", ext: ".zip", rust: true },
  { value: "tar.gz", label: "TAR.GZ", ext: ".tar.gz", rust: true },
  { value: "tar.xz", label: "TAR.XZ", ext: ".tar.xz", rust: false },
  { value: "tar.bz2", label: "TAR.BZ2", ext: ".tar.bz2", rust: false },
  { value: "tar.zst", label: "TAR.ZST", ext: ".tar.zst", rust: false },
  { value: "tar", label: "TAR", ext: ".tar", rust: true },
  { value: "7z", label: "7Z", ext: ".7z", rust: false },
];

/** Archiv erkennen wie src-tauri/src/fileops.rs (fmt_of). */
const ARCHIVE = /\.(zip|jar|war|apk|epub|nupkg|vsix|tar|tgz|txz|tbz2?|tzst|7z|rar|gz|xz|bz2|zst)$/i;
export const isArchive = (name: string) => ARCHIVE.test(name) && !/\.(docx|xlsx|pptx|odt)$/i.test(name);

/** Name ohne Archiv-Endung («site.tar.gz» → «site»), wie fileops::stem. */
export function archiveStem(name: string) {
  const m = /\.(tar\.(gz|xz|bz2|zst)|tgz|txz|tbz2?|tzst|tar|zip|7z|rar|gz|xz|bz2|zst|jar|war|apk|epub|nupkg|vsix)$/i.exec(name);
  return m && m.index > 0 ? name.slice(0, m.index) : name.includes(".") && name.lastIndexOf(".") > 0 ? name.slice(0, name.lastIndexOf(".")) : `${name} entpackt`;
}
