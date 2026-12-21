
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const [modulePath, home, backup, out, profile] = process.argv.slice(2);
const mod = await import(pathToFileURL(modulePath).href);
const fonts = mod.listImportedFonts(backup);
const same = { source: 'vanilla' };
const source = name => ({ source: name });
const arial = mod.inspectFont(fs.readFileSync('C:/Windows/Fonts/arial.ttf')).fontId;
const imported = { source: 'import', fontId: arial };
const recipes = {
  subtitles: { subtitles: source('classic'), hud_help: source('gta6') },
  labels: { hud_area: source('gta6'), hud_district: source('gta6'), hud_street: source('gta6'), hud_vehicle: same },
  cash: { cash: imported, timer: same },
  extended: { general_ui: source('gta6'), player_list: imported, player_rank: source('gta6'), timer: source('gta6') }
};
if (profile === 'import') {
  const candidates = ['arial.ttf', 'simhei.ttf', 'Noto Sans SC (TrueType).otf']
    .map(name => path.join('C:/Windows/Fonts', name))
    .filter(file => fs.existsSync(file));
  const records = candidates.map(file => mod.importFont(file, { backupDir: out }));
  const catalog = {
    schemaVersion: 1, gameBuild: "1158", platforms: mod.platforms, positions: mod.catalog,
    availability: {
      vanilla: fs.existsSync(path.join(backup, "update.rpf")),
      classic: fs.existsSync(path.join(home, "kits/base/base/data/fontmap.xml")),
      gta6: fs.existsSync(path.join(home, "kits/base/base-gta6/data/fontmap.xml")),
      import: process.platform === "win32"
    },
    fonts, sizes: { min: 85, max: 115, step: 5, default: 100 },
    sources: [
      ["vanilla", "游戏原版", "Original game", "ゲーム標準", "게임 기본"],
      ["classic", "旧版本", "Classic pack", "旧バージョン", "이전 버전"],
      ["gta6", "GTA6 风格", "GTA6 style", "GTA6 風", "GTA6 스타일"],
      ["import", "导入字体", "Imported font", "読み込んだフォント", "가져온 글꼴"]
    ].map(([id, zh_CN, en, jp, ko]) => ({ id, name: { zh_CN, en, jp, ko } }))
  };
  console.log(JSON.stringify({ fonts, records, catalog }));
} else {
  const options = profile === 'extended'
    ? { bodyFontPercent: 105, enFontPercent: 95 }
    : { bilingualSubtitles: profile === 'subtitles' };
  const positions = recipes[profile];
  const service = await mod.createFontCustom({ installerDir: home, vanillaRpf: path.join(backup, 'update.rpf'), backupDir: backup });
  const start = performance.now();
  const result = service.generate({ schemaVersion: 1, positions }, {
    ...options, onFile({ path: file, data }) {
      fs.writeFileSync(path.join(out, file.split('\\').at(-1)), data);
    }
  });
  const generateMs = performance.now() - start;
  const planStart = performance.now();
  service.generate({ schemaVersion: 1, positions }, { ...options, onFile() {} });
  const planMs = performance.now() - planStart;
  const previewPosition = { subtitles: 'subtitles', labels: 'hud_area', cash: 'cash', extended: 'player_list' }[profile];
  const sample = ['ABC 123', '任务完成', '任務完成', 'ミッション完了', '임무 완료'];
  const previews = mod.platforms.map((lang, index) => {
    const request = {
      position: previewPosition, lang, ...positions[previewPosition],
      text: (profile === 'cash' ? '$0123' : sample[index]) + '🧪', ...options
    };
    return [request, service.preview(request)];
  });
  if (profile === 'subtitles') {
    const req = { position: 'subtitles', lang: 'chinesesimp', source: 'classic', alias: '$Font2_cond', text: 'Mission 任务123🧪', ...options };
    previews.push([req, service.preview(req)]);
  } else if (profile === 'labels') {
    const req = { position: 'hud_vehicle', lang: 'chinesesimp', source: 'vanilla', text: '载具名 Vehicle 123🧪' };
    previews.push([req, service.preview(req)]);
  }
  const dependencies = [...new Set(Object.values(positions).map(({ source }) =>
    ({ classic: 'base', gta6: 'base-gta6' })[source]).filter(Boolean))].sort();
  const plan = {
    schemaVersion: 1, gameBuild: "1158",
    files: result.files, bytes: result.files.reduce((sum, file) => sum + file.size, 0), dependencies,
    platforms: mod.platforms.map(lang => {
      const bindings = (result.platforms.find(item => item.lang === lang)?.bindings ?? []).map(
        ({ required, ...rest }) => ({ ...rest, requiredCount: required.length, missing: [] }));
      return { lang, bindings, positions: mod.catalog.map(({ id }) => ({
        id, source: positions[id]?.source ?? 'vanilla', unchanged: !bindings.some(item => item.position === id)
      })) };
    })
  };
  console.log(JSON.stringify({ plan, generateMs, planMs, previews }));
}
