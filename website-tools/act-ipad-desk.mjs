export default async (p) => { const r = p.locator('#conn-rows tr[data-id]', { hasText: 'Werkstatt-PC' }).first(); await r.click(); await p.waitForTimeout(300);
  await r.locator('.door-desktop').click(); await p.waitForTimeout(2500); };
