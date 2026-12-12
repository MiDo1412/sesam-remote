export default async (p) => { const r = p.locator('#conn-rows tr[data-id], .card', { hasText: 'Studio-Mac' }).first(); await r.click(); await p.waitForTimeout(800); };
