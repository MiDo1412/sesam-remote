/** «Ohne Passwort anmelden»: SSH auf Schlüssel umstellen, auf Wunsch die Passwort-Anmeldung am Server sperren und
 *  für die GNOME-Bildschirmfreigabe ein zufälliges RDP-Passwort setzen (src-tauri/src/passwordless.rs).
 *  Läuft ganz über SSH, darum auf allen Plattformen gleich. */
import { invoke } from "@tauri-apps/api/core";
import { HOSTKEY_UNKNOWN, type Connection } from "./api";
import { askHostKey, askPassword } from "./ui";

/** RDP-Teil nur, wo Sesam die Freigabe per SSH einrichten kann: Linux mit Desktop-Freigabe, nicht Anmeldebildschirm. */
const gnomeRdp = (c: Connection) => !!c.rdpPort && c.rdpTarget !== "login" && !["windows", "macos"].includes(c.os);

export function openPasswordless(c: Connection, done: () => void) {
  const dlg = document.createElement("dialog");
  dlg.className = "unlock-desktop";
  dlg.setAttribute("aria-labelledby", "pwless-title");
  dlg.innerHTML = `<form class="sheet" method="dialog">
      <h2 id="pwless-title"></h2>
      <p class="note">Sesam erzeugt einen SSH-Schlüssel, trägt ihn mit der bisherigen Anmeldung auf dem Server ein und prüft die Anmeldung nur mit dem Schlüssel. Erst dann stellt Sesam die Verbindung um.</p>
      <label class="option warn"><span><b>Passwort-Anmeldung am Server sperren</b><small>Danach kommt per SSH niemand mehr mit Passwort auf den Server, auch andere Benutzer nicht. Braucht sudo, unter Windows ein Administratorkonto. Sesam prüft die Einstellung vorher, meldet sich danach neu an und nimmt die Sperre zurück, wenn das nicht klappt.</small></span><input type="checkbox" name="lock" /></label>
      <label class="option" data-rdp><span><b>RDP-Freigabe ohne Passwort</b><small></small></span><input type="checkbox" name="rdp" /></label>
      <p class="note pwless-result" role="status" hidden></p>
      <div class="row actions"><span></span><button type="submit">Abbrechen</button><button type="button" class="primary run">Umstellen</button></div>
    </form>`;
  dlg.querySelector("h2")!.textContent = `Ohne Passwort anmelden · ${c.name}`;
  const rdpRow = dlg.querySelector<HTMLElement>("[data-rdp]")!;
  rdpRow.hidden = !gnomeRdp(c);
  rdpRow.querySelector("small")!.textContent = `Für Linux mit GNOME: Sesam setzt für die Bildschirmfreigabe von ${c.user || "diesem Benutzer"} ein zufälliges Passwort, das nur Sesam kennt. Der Benutzer muss am Rechner angemeldet sein.`;
  const f = dlg.querySelector("form")!.elements as unknown as Record<"lock" | "rdp", HTMLInputElement>;
  f.rdp.checked = gnomeRdp(c) && c.rdpTarget === "session";
  const result = dlg.querySelector<HTMLElement>(".pwless-result")!;
  const run = dlg.querySelector<HTMLButtonElement>(".run")!;
  const cancel = dlg.querySelector<HTMLButtonElement>("button[type=submit]")!;
  document.body.append(dlg);
  dlg.onclose = () => dlg.remove();
  dlg.showModal();

  let trust: string | null = null;
  /** Aufruf mit einmaliger Rückfrage für einen unbekannten Host-Schlüssel. */
  const call = async <T>(cmd: string, args: Record<string, unknown>): Promise<T> => {
    for (;;) {
      try {
        return await invoke<T>(cmd, { id: c.id, trust, ...args });
      } catch (e) {
        if (trust === null && String(e).startsWith(HOSTKEY_UNKNOWN) && (trust = await askHostKey(c.address, String(e)))) continue;
        throw e;
      }
    }
  };
  run.onclick = async () => {
    run.disabled = true;
    result.hidden = false;
    result.textContent = "Sesam stellt um …";
    const lines: string[] = [];
    let changed = false;
    try {
      let sudo: string | null = null;
      for (;;) {
        try {
          lines.push(await call<string>("ssh_to_key", { lock: f.lock.checked, sudo }));
          changed = true;
          break;
        } catch (e) {
          const msg = String(e);
          if (sudo !== null || !(msg === "SUDO_PASSWORD" || msg.includes("stimmt nicht"))) throw e;
          sudo = await askPassword("Passwort für sudo", `sudo auf ${c.name} braucht das Passwort von ${c.user || "diesem Benutzer"}. Es wird nicht gespeichert.`, "Sperren");
          if (!sudo) throw new Error("Abgebrochen: Der Schlüssel ist eingerichtet, die Passwort-Anmeldung ist nicht gesperrt.");
          changed = true;
        }
      }
      if (f.rdp.checked && !rdpRow.hidden) lines.push(await call<string>("rdp_auto_password", {}));
      result.textContent = lines.join("\n\n");
      run.hidden = true;
      cancel.textContent = "Fertig";
    } catch (e) {
      result.textContent = [...lines, `Nicht fertig: ${e}`].join("\n\n");
      run.disabled = false;
      run.textContent = "Nochmals versuchen";
    } finally {
      if (changed || lines.length) done();
    }
  };
}
