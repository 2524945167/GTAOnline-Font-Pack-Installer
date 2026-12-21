# 组件制作说明（kit 格式 1）

2026-12-14。组件（kit）是安装器的最小功能单位：一个目录，或者打包后的一个 `.gtakit` 文件。安装器自带的功能和玩家做的组件用的是同一种格式，能力完全相同。

每个操作能填什么、怎么填，见 [06a-操作参考](06a-操作参考.md)。它由安装器的程序定义生成，和安装器实际接受的格式一致。

## 0. 快速上手：用组件工坊做第一个组件

目标：做一个把血条改成紫色的组件，颜色能让玩家自己调。

1. 打开安装器，进「组件工坊」，点「新建组件」，名称填「我的血条」，ID 填 `my-health`。
2. 切到「参数」，点「添加参数」。ID 改成 `myHealth`，名称改成「血条颜色」，类型选「颜色」，默认值填 `142,78,198`（红、绿、蓝，这是紫色）。
3. 切到「操作」，点「添加操作」，选 `hudColors`，再点卡片里的「添加」。
4. 「HUD 颜色名」填 `HUD_COLOUR_GREEN`；颜色来源选「用参数：血条颜色 (myHealth)」。
5. 点右上角「试合成」。显示「合成成功 · 改动 1 个文件」就说明写对了。试合成只算这一个组件，只写临时目录，不碰游戏文件。
6. 点「保存」。组件会出现在「我的组件」里，勾选后点「安装」就装进游戏。
7. 想分享给别人，点「导出」，得到一个 `.gtakit` 文件，对方双击或拖进安装器窗口即可。

不知道要改的东西叫什么时：

- 在「文件」页的「游戏文件」里按文件名搜索，文本文件可以直接看内容，里面的标签名、颜色名就是要填的键。搜到的路径可以整段复制到操作里。例如 HUD 颜色名都在 `hudcolor.dat` 里。
- 搜索看到的是游戏目录里现在的文件，装过组件的话是改过的；合成则总是从原版文件开始。
- 打开安装器的 `kits` 文件夹，自带组件就是现成的例子，见第 9 节。

## 1. 目录结构

```
<kit-id>/
  kit.json        必需：元数据和配置
  data/           可选：组件自带的文件，在配置里用 kit:data/… 引用
  .imported       自动生成：导入时间（毫秒），决定优先级，不要手写，不要打进包里
```

- 自带组件放在安装器的 `kits/<分组>/<id>/`，导入的放在 `kits/<id>/`，组件工坊做的放在 `kits/custom/<id>/`。安装器递归扫描 `kits/` 下所有含 `kit.json` 的目录。
- `.gtakit` 就是这个目录的 zip（根目录直接是 `kit.json`），大文件可以不压缩（Stored），支持 zip64。

## 2. kit.json 字段

| 字段 | 类型 | 缺省 | 说明 |
|---|---|---|---|
| `format` | 数字 | 1 | 格式版本，现在是 1 |
| `id` | 字符串 | 必填 | 小写字母、数字、`-`，以字母或数字开头。全局唯一 |
| `name` | 字符串或多语言对象 | 必填 | 显示名。多语言写法 `{"zh_CN": "…", "en": "…", "jp": "…", "ko": "…"}`，缺的语言用 zh_CN，没有 zh_CN 就用已写的其他语言 |
| `desc` | 同上 | 空 | 一句话说明 |
| `version` | 整数 | 1 | 组件版本。比已安装的大时，界面提示「有新版本」 |
| `minInstaller` | 字符串 | `1.0.0` | 需要的最低安装器兼容版本 |
| `group` | 字符串 | 无 | 分组名（旧版界面按它分组） |
| `order` | 数字 | 0 | 同组内排序 |
| `default` | 布尔 | false | 首次使用时默认勾选 |
| `required` | 布尔 | false | 基础组件，总是安装 |
| `exclusive` | 字符串 | 无 | 互斥组名：同组只能选一个 |
| `conflicts` | 字符串数组 | `[]` | 与这些组件 id 冲突，勾选一个会取消另一个 |
| `replaces` | 字符串数组 | `[]` | 取代旧的组件 id（迁移已安装的选择） |
| `external` | 布尔 | false | 大体积、单独分发的外部包（界面加「外部包」标签） |
| `patch` | 布尔 | false | 一次性补丁：导入后立即写入游戏，不出现在组件列表 |
| `game` | 字符串 | 无 | 适用的游戏构建号，例如 `"1158"` |
| `online` | 布尔 | false | 只是标签，安装器不据此拦截任何东西 |
| `tags` | 字符串数组 | `[]` | 界面上显示的标签 |
| `nightBaseline` | 布尔 | true | 画面类组件是否叠加夜间亮度底线 |
| `generator` | 字符串 | 无 | 参数化生成器：`traffic`、`trafficCars`、`explosion`、`nightBoost`（见附录） |
| `params` | 数组 | `[]` | 玩家可调的参数，见第 4 节 |
| `config` | 对象 | `{}` | 操作表：键是操作名，值是该操作的配置，见第 3 节 |
| `autoInstall` | 布尔 | false | 一键安装：打开 `.gtakit` 时主按钮是「导入并安装」 |
| `placement` | 对象 | 无 | 在界面上出现的位置，见第 5 节 |

## 3. config：操作

`config` 的每个键是一个操作名（共 46 个，例如 `hudColors`、`tcSet`、`replaceFiles`、`xmlValues`、`gxt2Set`、`rpfReplace`、`mounts`、`rootFiles`），值是这个操作的配置。一个组件里每种操作最多出现一次；需要改多处时，在同一个操作的配置里列多项。

### 3.1 游戏内路径

```
update.rpf\common\data\pickups.meta
update.rpf\x64\patch\data\cdimages\scaleform_minimap.rpf\minimap.ytd
x64a.rpf\data\effects\ptfxassetinfo.ymt
update\x64\dlcpacks\mpheist4\dlc.rpf\x64\…
```

- 第一段是游戏目录下的归档（相对游戏目录），后面是归档内的路径，嵌套归档直接接着写。
- 分隔符用 `\`（JSON 里写 `\\`）或 `/` 都可以。
- 任意归档都可以写，包括基础归档 `x64*.rpf`、`common.rpf` 和 `dlcpacks` 里的 `dlc.rpf`。第一次写某个归档时安装器会备份原文件，「还原」会全部恢复。
- 游戏根目录的散文件（例如 `dxgi.dll`）用 `rootFiles` / `rootTrees`。

### 3.2 组件自带的文件

配置里任何来源路径都可以写 `kit:data/…`，指向组件目录里的文件，例如：

```json
"replaceFiles": {
  "update.rpf\\x64\\textures\\script_txds.rpf\\hud.ytd": "kit:data/hud.ytd"
}
```

`kit:` 后面的路径不能用 `..` 跳出组件目录。在工坊里，用「文件」页的「添加文件…」或「提取到组件」把文件放进来。

RPF 文件要注意：加密的 `.rpf` 改名后就打不开，所以组件里的文件名要和游戏里的目标文件名一致。

### 3.3 自己填写的键（工坊里的 newKey）

不少操作的配置是一张「键 → 值」的表，键由作者自己写。最外层通常是要改的游戏文件，里面一层是文件里的某一项：

```json
"xmlValues": {
  "update.rpf/common/data/gameconfig.xml": {
    "VehicleUpperLimit": 130
  }
}
```

这里 `update.rpf/common/data/gameconfig.xml` 和 `VehicleUpperLimit` 都是自己填的键，`130` 是值。

`newKey`（以及 `newKey-1`、`newKey-2`……）不是游戏里的东西，也不是关键字。它是在工坊表单里点「添加」后生成的占位名，表示这个键还没填。留着它，安装器会真的去找名叫 `newKey` 的文件、标签或颜色：多数操作找不到就报错，天气类操作（如 `tcSet`）则直接跳过，不提示，改动也不生效。表单里没填的键会标红；切到 JSON 时看到 `newKey`，把它改成真正的键即可。

常用操作的键：

| 操作 | 第 1 层 | 第 2 层 | 第 3 层 |
| --- | --- | --- | --- |
| `replaceFiles`、`files`、`texClear` | 游戏内文件路径 | | |
| `rootFiles` | 游戏目录下的相对路径 | | |
| `gxt2Set` | 游戏内文件路径 | 文本键 | |
| `xmlValues`、`xmlAll`、`xmlScale` | 游戏内文件路径 | XML 标签名 | |
| `xmlAttr` | 游戏内文件路径 | XML 标签名 | 属性名 |
| `textAll` | 游戏内文件路径 | 要查找的原文 | |
| `texTint` | 游戏内文件路径 | 纹理名 | |
| `psoFloats`、`psoMul` | 游戏内文件路径 | 结构名 | 字段名 |
| `hudColors` | HUD 颜色名，如 `HUD_COLOUR_WHITE` | | |
| `poolSizes` | 资源池名，如 `Vehicles` | | |
| `tcSet` | 天气数值行名 | | |
| `tcRow`、`tcMul` | 天气文件名，如 `w_clear.xml`，`*` 表示全部 | 天气数值行名 | |
| `tcModSet`、`tcModAdd` | 修饰器名 | 字段名 | |

颜色值写成 `[红, 绿, 蓝]`，`hudColors` 要写四个数 `[红, 绿, 蓝, 不透明度]`，每个数 0 到 255；也可以整个写成 `"{{参数ID}}"` 引用颜色参数。工坊表单里直接用取色器选。

全部操作的键和示例见 [06a-操作参考](06a-操作参考.md) 里每个操作的「自己填写的键」。

### 3.4 执行顺序

操作分阶段执行（阶段名见附录），同一阶段内按组件顺序。读改写类操作（改 XML 数值、timecycle、gxt2 等）依次叠加，不算冲突。

## 4. params：玩家可调的参数

```json
"params": [
  { "id": "pickupRadius", "label": {"zh_CN": "拾取范围", "en": "Pickup Range"},
    "type": "number", "min": 0.25, "max": 3, "step": 0.25, "default": 1, "unit": "×" },
  { "id": "wheel", "label": "武器轮盘", "type": "color", "default": [142, 78, 198, 255], "alpha": true },
  { "id": "lockTime", "label": "锁定时间", "type": "switch", "default": 1, "advanced": true }
]
```

| 字段 | 说明 |
|---|---|
| `id` | 只能用字母、数字和下划线，不能用连字符。全局唯一：不同组件之间也不能重复，否则会共用同一个值 |
| `label` | 字符串或多语言对象 |
| `type` | `number`（滑块）、`switch`（开关，值 0/1）、`color`（`[r,g,b]` 或带透明度 `[r,g,b,a]`）；车流专用的 `vehicles`、`vehicleStyles`、`vehicleColors`；载具参数用的 `vehicleHandling`（配合 `handling` 操作）；武器参数用的 `weaponStats`（配合 `weapons` 操作）；只能改弹药携带上限的 `ammoStats`（同样配合 `weapons` 操作）；`choices`（多选，值是勾选的选项 `id` 列表，至少一个） |
| `default` | 默认值 |
| `min` / `max` / `step` / `unit` | 数值参数的范围、步长、单位 |
| `alpha` | 颜色参数是否可调透明度 |
| `options` | `choices` 的选项：`[{"id": "RAIN", "label": {"zh_CN": "雨天"}}]` |
| `advanced` | 折叠到「更多参数」里 |

**在配置里引用**：任何字符串值写成 `"{{参数id}}"`，安装时替换成玩家设定的值（数值、开关、颜色都可以），例如 `"radius": "{{pickupRadius}}"`。必须整个值都是 `{{…}}`，不能夹在别的文字中间。

### 4.1 生成器

`generator` 让安装器按参数自动算出配置，不用写 `config`。参数的 `id` 是固定的，没写的参数按 1 倍（不改）处理：

| 生成器 | 参数 id | 说明 |
|---|---|---|
| `nightBoost` | `nightBoost` | 夜间提亮幅度，0 到 100，0 为不改 |
| `traffic` | `traffic_cars`、`traffic_parked`、`traffic_peds`、`traffic_police` 等 | 车辆、行人、警察的数量倍率；完整列表见自带组件 `kits/traffic/traffic-custom` |
| `explosion` | `shakeAmp`、`radius`、`shakeOff` | 爆炸震动、半径的倍率，以及是否关闭震动。用 `shakeOff` 时要把自带组件 `kits/gameplay/camshake-custom` 的 `data/cameras.ymt` 一起复制过来 |
| `trafficCars` | `cars_list`、`cars_style`、`cars_colors` | 依赖一整套车辆数据，只能复制自带组件 `kits/traffic/traffic-cars-custom` 再改 |

这些参数和自带组件的参数同名，会共用同一个值：玩家以前设过的话，以设过的值为准，不用这里的 `default`，试合成也一样。

```json
{
  "format": 1,
  "id": "my-night",
  "name": "夜晚更亮",
  "generator": "nightBoost",
  "params": [
    { "id": "nightBoost", "label": "增亮", "type": "number", "min": 0, "max": 100, "step": 10, "default": 80, "unit": "%" }
  ]
}
```

## 5. placement：接到现有功能上

```json
"placement": { "page": "visual" }
"placement": { "page": "visual", "item": "style", "as": "option" }
```

| 字段 | 说明 |
|---|---|
| `page` | `features.json` 的页面 id：`fonts`、`visual`、`materials`、`traffic`、`play`、`interface` |
| `item` | 可选。页面里某个选项的 id（例如画面页的 `style`） |
| `as` | `switch`：作为一个开关出现在页面末尾（缺省）；`option`：作为 `item` 的一个选项 |

不写 `placement` 时，组件显示在「我的组件」。页面或选项 id 不存在时，组件照常可用，界面上提示位置无效。

## 6. 优先级和覆盖

- 自带组件优先级为 0；导入和工坊组件的优先级是 `.imported` 里的导入时间，越晚越高。
- 两个组件整个替换同一个文件、或者把同一个配置值改成不同的值时，优先级高的生效，安装完成后列出「[覆盖] 路径：以「X」为准，「Y」的改动未生效」。
- 优先级相同的两个组件冲突时报错（两个自带组件不应互相覆盖）。
- 一个组件整个替换某个归档（`rpfReplace`），另一个组件再改归档里的文件，改动会写进替换后的归档。

## 7. 安全和线上

安装器内不设任何拦截：任何文件、任何归档都可以写。有些文件会被 GTA 线上锁校验，改了以后加入公开战局会提示「资产不兼容」，组件工坊的「试合成」会在改动列表里标出「线上锁」「疑似线上锁」。没有标出不代表一定安全：修改游戏文件本身就有被检测的风险，线上使用请自行斟酌。

## 8. 最小示例

```json
{
  "format": 1,
  "id": "my-hud-red",
  "name": { "zh_CN": "红色血条", "en": "Red Health Bar" },
  "desc": "把血条改成可调的颜色",
  "version": 1,
  "autoInstall": true,
  "placement": { "page": "interface" },
  "params": [
    { "id": "myHealth", "label": "血条颜色", "type": "color", "default": [220, 40, 40] }
  ],
  "config": {
    "hudColors": { "HUD_COLOUR_GREEN": "{{myHealth}}" }
  }
}
```

把这段保存成 `kit.json`，单独压缩成 zip（打开压缩包直接看到 `kit.json`，外面不要再套文件夹），扩展名改成 `.gtakit`，拖进安装器就能导入。

## 9. 现成的例子

安装器 `kits` 文件夹里的自带组件，用的就是这份格式，可以打开 `kit.json` 对照：

| 想做什么 | 操作 | 参考组件 |
|---|---|---|
| 改 HUD 颜色 | `hudColors` | `kits/interface/hud-armor-jobs` |
| 改 XML、meta 里的数值 | `xmlValues` | `kits/traffic/traffic-none` |
| 改文本文件里的文字 | `textAll` | `kits/gameplay/no-scars` |
| 改拾取距离 | `pickups` | `kits/gameplay/press-e-pickup` |
| 改天气、雾 | `tcSet` | `kits/visual/tweak-fog` |
| 按时间点改光照、提亮夜晚 | `tcRow`、`tcNight` | `kits/visual/clouds-sunny`、`clouds-night` |
| 去掉镜头滤镜 | `tcModClear`、`texClear` | `kits/visual/tweak-no-scope-filters`、`tweak-no-avenger-filters` |
| 整份替换游戏文件 | `replaceFiles` | `kits/interface/hud-playerlist` |
| 用整个文件夹替换 | `trees` | `kits/interface/skip-logos` |
| 替换或新增整个 RPF | `rpfReplace`、`mounts` | `kits/interface/ps3-map` |
| 改路灯颜色 | `lightStyle` | `kits/material/streetlights` |
| 翻译游戏内网页 | `webText` | `kits/interface/web-zh-hans` |
| 改字幕字体 | `subtitleFonts` | `kits/style/bilingual-subtitles` |

`popVehicles` 和 `carStyles` 由 `trafficCars` 生成器自动填写，一般不用手写。

天气文件里每一行有 13 个数，依次对应一天里的 13 个时间点，第 0 列是 0 点，第 12 列是 24 点。

## 10. 试合成的常见提示

| 提示 | 原因 |
|---|---|
| 找不到工作区条目 | 游戏内路径写错了，或者原版没有这个文件。新增文件要用 `files`，不能用 `replaceFiles` |
| 命中数为 0 | 文件里没有这个标签、颜色名或原文。逐字核对，包括大小写 |
| 操作 … 的配置无效 | 值的类型不对，或者 `{{参数id}}` 引用了不存在的参数 |
| 文件不存在、读取 … 失败 | `kit:data/…` 指向的文件还没加进组件 |
| RPF 无效 | RPF 被改过名，见 3.2 |
| 合成成功，改动 0 个文件 | 没有报错但也没有效果：名字没写对，或者填的值本来就和原版一样；用了参数的，看看同名参数是不是以前设过别的值。天气类操作遇到不认识的名字就是这样 |
