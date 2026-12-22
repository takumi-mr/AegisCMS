# Changelog

## [0.15.0](https://github.com/takumi-mr/AegisCMS/compare/v0.14.0...v0.15.0) (2026-12-22)


### Features

* **deploy:** add a Kubernetes multi-instance example and move the Caddy setup to deploy/caddy ([#528](https://github.com/takumi-mr/AegisCMS/issues/528)) ([ba2d8a3](https://github.com/takumi-mr/AegisCMS/commit/ba2d8a3b0c68a7b832dc611caa7b35a9abaaf9b1))
* **server:** distribute installed themes and plugins to every instance ([#506](https://github.com/takumi-mr/AegisCMS/issues/506)) ([f166cd4](https://github.com/takumi-mr/AegisCMS/commit/f166cd49c1630ec77643192f88fe1c3fd0dcb3de))
* **server:** follow the page language in contact and newsletter ([#524](https://github.com/takumi-mr/AegisCMS/issues/524)) ([ab8f191](https://github.com/takumi-mr/AegisCMS/commit/ab8f19144a246204331ab81f4e1826219534b0fb))
* **server:** record the language a product review was written in ([#523](https://github.com/takumi-mr/AegisCMS/issues/523)) ([4dfd744](https://github.com/takumi-mr/AegisCMS/commit/4dfd744fdae088faf074ae86d9a9907c6756bbf4))
* **server:** send newsletter issues in the subscriber's language ([#525](https://github.com/takumi-mr/AegisCMS/issues/525)) ([70cb34f](https://github.com/takumi-mr/AegisCMS/commit/70cb34f530f9a912b83e8614795fe8ae671ce85c))


### Bug Fixes

* **admin:** name the two-factor authentication inputs ([#516](https://github.com/takumi-mr/AegisCMS/issues/516)) ([3886915](https://github.com/takumi-mr/AegisCMS/commit/38869152bee754ad117e7af29d64ef538d50733e))
* **deps:** update lettre, wasmtime and yanked crates for cargo audit ([#532](https://github.com/takumi-mr/AegisCMS/issues/532)) ([878534e](https://github.com/takumi-mr/AegisCMS/commit/878534eb44204f979316d39e7913d485f164e65c))
* **plugin-builder:** show the real result of a rebuild ([#517](https://github.com/takumi-mr/AegisCMS/issues/517)) ([062efda](https://github.com/takumi-mr/AegisCMS/commit/062efdab0f6f7d519876ec73280a21a67c59c1e3))
* **plugin:** return nothing instead of freed input when a content hook fails ([#512](https://github.com/takumi-mr/AegisCMS/issues/512)) ([de760ab](https://github.com/takumi-mr/AegisCMS/commit/de760abc3a11759d95c2530f1d824870b1585eed))
* **server:** apply site, SEO and header settings on every instance ([#507](https://github.com/takumi-mr/AegisCMS/issues/507)) ([98f0fdc](https://github.com/takumi-mr/AegisCMS/commit/98f0fdc473dc3b5bc66965c18f606781f7f8e453))
* **server:** prepare tables one instance at a time at startup ([#508](https://github.com/takumi-mr/AegisCMS/issues/508)) ([146f10f](https://github.com/takumi-mr/AegisCMS/commit/146f10f3e340d7ab5dc7525e3038e2d84327c7de))
* **server:** purge the CDN again after changes reach every instance ([#509](https://github.com/takumi-mr/AegisCMS/issues/509)) ([08994db](https://github.com/takumi-mr/AegisCMS/commit/08994db6c0279b19796295567eb51af641d61355))
* **server:** save the switched theme and apply it on every instance ([#504](https://github.com/takumi-mr/AegisCMS/issues/504)) ([caf3e4d](https://github.com/takumi-mr/AegisCMS/commit/caf3e4d9002d406dfd9c638fd983e7b025c18884))
* **server:** share the audit notification limit between instances ([#510](https://github.com/takumi-mr/AegisCMS/issues/510)) ([25f07e7](https://github.com/takumi-mr/AegisCMS/commit/25f07e747dbc4c7749f7d97991f3f210662cacfa))

## [0.14.0](https://github.com/takumi-mr/AegisCMS/compare/v0.13.0...v0.14.0) (2026-12-07)


### ⚠ BREAKING CHANGES

* **server:** Web setup requires a configured setup token. Uploads to existing storage keys return a conflict.
* **auth:** staff email addresses must be unique. Migration 0008 fails (and the server does not start) if users share an email address; fix the duplicates before upgrading (docs/authentication.md).
* **members:** POST /api/v1/members/verify requires "password".

### Features

* **admin:** add manual translation to the editor ([#482](https://github.com/takumi-mr/AegisCMS/issues/482)) ([efb44e8](https://github.com/takumi-mr/AegisCMS/commit/efb44e827aa46f84251bfa851daa7937930e7f54))
* **admin:** add the automatic translation button and job status to the editor ([#487](https://github.com/takumi-mr/AegisCMS/issues/487)) ([c2e340e](https://github.com/takumi-mr/AegisCMS/commit/c2e340e27ac97ac34adbf9387dc89c1a046501c0))
* **admin:** show store updates of installed plugins and themes ([#444](https://github.com/takumi-mr/AegisCMS/issues/444)) ([efaf5bb](https://github.com/takumi-mr/AegisCMS/commit/efaf5bb27bec10d040e15108bbe5494ac4720d15))
* **admin:** translate products and variants in the shop screen ([#497](https://github.com/takumi-mr/AegisCMS/issues/497)) ([218a615](https://github.com/takumi-mr/AegisCMS/commit/218a6156faf07612dbadbdb788da756e6f0786e0))
* **plugin:** add the translate hook, SDKs and [i18n.translation] settings ([#485](https://github.com/takumi-mr/AegisCMS/issues/485)) ([2cc14fc](https://github.com/takumi-mr/AegisCMS/commit/2cc14fcad056971d324f79c37d874bb7d379df32))
* **schema:** add language columns and settings for multilingual content ([#479](https://github.com/takumi-mr/AegisCMS/issues/479)) ([cbc0999](https://github.com/takumi-mr/AegisCMS/commit/cbc09996eb69540a1397b8eca167543ed0b38a83))
* **server:** add locale to the headless API and MCP, and fix related articles of a translation ([#490](https://github.com/takumi-mr/AegisCMS/issues/490)) ([ea42bbe](https://github.com/takumi-mr/AegisCMS/commit/ea42bbee2f89a28df18c1e9da8f5300609b6bf45))
* **server:** add translations to the content API ([#480](https://github.com/takumi-mr/AegisCMS/issues/480)) ([4577922](https://github.com/takumi-mr/AegisCMS/commit/4577922c48d68b3442bd0988622c29b72ed1bf3e))
* **server:** check the store for updates of installed packages ([#442](https://github.com/takumi-mr/AegisCMS/issues/442)) ([ce9311e](https://github.com/takumi-mr/AegisCMS/commit/ce9311e0b6a34ad22ebc9818717d2639d74295f7))
* **server:** give declarative queries a result per language ([#491](https://github.com/takumi-mr/AegisCMS/issues/491)) ([f966ba6](https://github.com/takumi-mr/AegisCMS/commit/f966ba682818c91099adf1e94695c5fc4ab1f86e))
* **server:** keep the language after a form, follow the source for comments, and confirm unsaved edits ([#493](https://github.com/takumi-mr/AegisCMS/issues/493)) ([8e83024](https://github.com/takumi-mr/AegisCMS/commit/8e830243ce26435b2a03cdd8d412c22173aa057d))
* **server:** keep the language of a member and use it for member emails ([#495](https://github.com/takumi-mr/AegisCMS/issues/495)) ([0af1222](https://github.com/takumi-mr/AegisCMS/commit/0af12226398715025ea271d89b586b89d6b6ab94))
* **server:** make oEmbed follow the language prefix and finish the shop notes ([#498](https://github.com/takumi-mr/AegisCMS/issues/498)) ([b36c1aa](https://github.com/takumi-mr/AegisCMS/commit/b36c1aa4311a640afd4e1fba792c08aa65b8fe99))
* **server:** record the language of an order and use it for names, emails and checkout ([#494](https://github.com/takumi-mr/AegisCMS/issues/494)) ([bb0b297](https://github.com/takumi-mr/AegisCMS/commit/bb0b2976dcf2a868585dee32f62ff0a1fdd4cee1))
* **server:** rotate the store's catalog key with an announcement ([#447](https://github.com/takumi-mr/AegisCMS/issues/447)) ([f8005c9](https://github.com/takumi-mr/AegisCMS/commit/f8005c91d71da9d176a83fb547508184fc4703c1))
* **server:** send a Stripe product tax code for member purchases ([#451](https://github.com/takumi-mr/AegisCMS/issues/451)) ([c389d70](https://github.com/takumi-mr/AegisCMS/commit/c389d70d8eb03120c9eba5da9ee6ee929e57ec3f))
* **server:** serve translations on the public site under a language prefix ([#481](https://github.com/takumi-mr/AegisCMS/issues/481)) ([9241b19](https://github.com/takumi-mr/AegisCMS/commit/9241b191370fbf0b62bbdb062b2754e0f60e336d))
* **server:** show translation states in the list and check slugs and default_locale at startup ([#489](https://github.com/takumi-mr/AegisCMS/issues/489)) ([7688c4c](https://github.com/takumi-mr/AegisCMS/commit/7688c4c2138ba2d6bc6b0011895cba1f1c1ab86d))
* **server:** translate categories, tags and the site name ([#483](https://github.com/takumi-mr/AegisCMS/issues/483)) ([a8299c3](https://github.com/takumi-mr/AegisCMS/commit/a8299c374e8ee5d83a6bdde775771bd4d7db0f66))
* **server:** translate content automatically with the translate hook ([#486](https://github.com/takumi-mr/AegisCMS/issues/486)) ([8a47e47](https://github.com/takumi-mr/AegisCMS/commit/8a47e4747731886766a802bca18417cb65f4fe4c))
* **server:** translate shop products ([#484](https://github.com/takumi-mr/AegisCMS/issues/484)) ([95ad36c](https://github.com/takumi-mr/AegisCMS/commit/95ad36c4de72ea06cee0032cbc030dc957827d07))
* **server:** translate variant names and attribute labels ([#496](https://github.com/takumi-mr/AegisCMS/issues/496)) ([30f2d01](https://github.com/takumi-mr/AegisCMS/commit/30f2d01ec69f93426252732cde7fa49ba2b7e323))


### Bug Fixes

* **auth:** close the token, login limit, SSO and setup races ([#461](https://github.com/takumi-mr/AegisCMS/issues/461)) ([4cce933](https://github.com/takumi-mr/AegisCMS/commit/4cce933ec739e38f4e033a34579d5da7f6b15683))
* **commerce:** close the refund, subscription and review races ([#460](https://github.com/takumi-mr/AegisCMS/issues/460)) ([f62c539](https://github.com/takumi-mr/AegisCMS/commit/f62c539d85c150c881c0342c397e94fed9841341))
* **core:** check a backup against the destination before restoring it ([#477](https://github.com/takumi-mr/AegisCMS/issues/477)) ([13c2af6](https://github.com/takumi-mr/AegisCMS/commit/13c2af6817752875546dc0342fabd6f3db695a8b))
* **core:** hash inline styles and scripts with newlines as the browser reads them ([#466](https://github.com/takumi-mr/AegisCMS/issues/466)) ([f73af3f](https://github.com/takumi-mr/AegisCMS/commit/f73af3fed7a3cca627626de19dbc96f1714510d3))
* **db:** rebuild query columns after all queries of a type come back ([#476](https://github.com/takumi-mr/AegisCMS/issues/476)) ([73ebac9](https://github.com/takumi-mr/AegisCMS/commit/73ebac9ec7b0902b72d93de37678dd5b5e0b4d4f))
* **deps:** update admin glob, minimatch and ws for security advisories ([#472](https://github.com/takumi-mr/AegisCMS/issues/472)) ([bfb4697](https://github.com/takumi-mr/AegisCMS/commit/bfb469747f2672bd7e603084e77603d7542b90d8))
* **deps:** update curve25519-dalek to 5.1.0 for RUSTSEC-2026-0620 ([#468](https://github.com/takumi-mr/AegisCMS/issues/468)) ([e8b3d38](https://github.com/takumi-mr/AegisCMS/commit/e8b3d389f515e035f46a466e8db9a67d11a65044))
* **members:** require the sign-up password to confirm an email address ([#458](https://github.com/takumi-mr/AegisCMS/issues/458)) ([28fc555](https://github.com/takumi-mr/AegisCMS/commit/28fc55507aeeaae70dbb013780fa8cb454ef3f93))
* **members:** write only the changed member columns and close the account races ([#459](https://github.com/takumi-mr/AegisCMS/issues/459)) ([782cb6d](https://github.com/takumi-mr/AegisCMS/commit/782cb6da77aab397d2607b21390dd864efb8b8fa))
* **server:** close the forum visibility leaks and the block-name tag injection ([#457](https://github.com/takumi-mr/AegisCMS/issues/457)) ([d8badd8](https://github.com/takumi-mr/AegisCMS/commit/d8badd82969861776a20010093b48e1990f3995e))
* **server:** close the forum, newsletter, notification queue and package races ([#462](https://github.com/takumi-mr/AegisCMS/issues/462)) ([f48c786](https://github.com/takumi-mr/AegisCMS/commit/f48c786bc89bdb4324e0c77226821aae916a6734))
* **server:** close the urgent 2FA and token revocation gaps from the security audit ([#456](https://github.com/takumi-mr/AegisCMS/issues/456)) ([5579731](https://github.com/takumi-mr/AegisCMS/commit/5579731d942eeb3442e212178b441b0b00c379ee))
* **server:** harden admin changes, the shop and the public pages, and remove the audit reports ([#463](https://github.com/takumi-mr/AegisCMS/issues/463)) ([47cb6ec](https://github.com/takumi-mr/AegisCMS/commit/47cb6ecd05be7016cb1511cd60e0a06fb6a13f2e))
* **server:** harden storage, web setup, and Wasm dependencies ([#469](https://github.com/takumi-mr/AegisCMS/issues/469)) ([f863007](https://github.com/takumi-mr/AegisCMS/commit/f86300775106a235850e46ddd23a2805b516c8af))
* **server:** keep the checked source version when restoring a translation ([#488](https://github.com/takumi-mr/AegisCMS/issues/488)) ([2c236bf](https://github.com/takumi-mr/AegisCMS/commit/2c236bf27cf75631ef2310a0b6032687041fb07f))
* **server:** read a scheduled subscription cancel from cancel_at too ([#450](https://github.com/takumi-mr/AegisCMS/issues/450)) ([26eb198](https://github.com/takumi-mr/AegisCMS/commit/26eb198aa6fc4ca57d56e7471d44917dfac87575))
* **server:** recompute queries when referenced content changes ([#475](https://github.com/takumi-mr/AegisCMS/issues/475)) ([6c9873b](https://github.com/takumi-mr/AegisCMS/commit/6c9873b8902b52d20ade52d48555c5cc62446f70))
* **server:** reload public projections on cluster resync ([#471](https://github.com/takumi-mr/AegisCMS/issues/471)) ([4352fb5](https://github.com/takumi-mr/AegisCMS/commit/4352fb539b947736b7e25cbb47f017a01707c519))
* **server:** resolve slug relations against source rows only ([#492](https://github.com/takumi-mr/AegisCMS/issues/492)) ([d76b1c6](https://github.com/takumi-mr/AegisCMS/commit/d76b1c69e3327ca28d57fbe5d2b84bc31b8a39d5))
* **server:** show the source's comment setting for translations in the comments list ([#499](https://github.com/takumi-mr/AegisCMS/issues/499)) ([0fcd5e9](https://github.com/takumi-mr/AegisCMS/commit/0fcd5e9088be4359f64c3940cd1163eeb9379ffe))
* **server:** synchronize system settings across nodes ([#470](https://github.com/takumi-mr/AegisCMS/issues/470)) ([0d69613](https://github.com/takumi-mr/AegisCMS/commit/0d69613aea2b5dbc2ecfc60055f8f2cf286ea09b))

## [0.13.0](https://github.com/takumi-mr/AegisCMS/compare/v0.12.0...v0.13.0) (2026-11-28)


### ⚠ BREAKING CHANGES

* **theme:** a site whose active theme is one of the moved themes shows the built-in look until that theme is installed from the store (Admin Studio > Themes > Store). docs/upgrade.md describes it.
* **plugin:** a site running with the shipped config/default.toml (or a copy of its [plugins] section) loses code highlighting and diagrams until it enables those plugins again in Admin Studio > Plugins or in [plugins].enabled. docs/upgrade.md describes it.
* a site running with the shipped config/default.toml (or a copy of its [plugins] section) loses code highlighting and diagrams until it enables those plugins again in Admin Studio > Plugins or in [plugins].enabled. docs/upgrade.md describes it.
* **plugin:** these plugins are no longer bundled. A site that has any of them enabled does not start until they are installed again from the store. docs/upgrade.md describes the steps.

### Features

* **admin:** install and update plugins and themes from the store ([#433](https://github.com/takumi-mr/AegisCMS/issues/433)) ([5c8092d](https://github.com/takumi-mr/AegisCMS/commit/5c8092dc3565721275d7f709702de00d0e72e571))
* **plugin:** stop bundling the official plugins moved to the store ([#432](https://github.com/takumi-mr/AegisCMS/issues/432)) ([48f52ff](https://github.com/takumi-mr/AegisCMS/commit/48f52ffa0b207d0bea0e0c238f5f59b8efecb85c))
* **plugin:** stop bundling the remaining official plugins ([#438](https://github.com/takumi-mr/AegisCMS/issues/438)) ([c107bf7](https://github.com/takumi-mr/AegisCMS/commit/c107bf784a2001845995fa0ffaebb3dc6c392b27))
* recommend packages on the Store tab and enable no plugin by default ([#437](https://github.com/takumi-mr/AegisCMS/issues/437)) ([0103519](https://github.com/takumi-mr/AegisCMS/commit/0103519ac9d29de58a2d45881683aa14dc1db5c7))
* **server:** install plugins and themes from the package store ([#429](https://github.com/takumi-mr/AegisCMS/issues/429)) ([d0c980a](https://github.com/takumi-mr/AegisCMS/commit/d0c980acb1f980486ec2d4e895bcc1941d1bc55b))
* **server:** keep installed plugins and themes apart from bundled ones ([#431](https://github.com/takumi-mr/AegisCMS/issues/431)) ([49f8abc](https://github.com/takumi-mr/AegisCMS/commit/49f8abc92bccd9c90d4ea3346eec4bf621e00703))
* **server:** pick previous and next articles from a core setting ([#436](https://github.com/takumi-mr/AegisCMS/issues/436)) ([0daf05d](https://github.com/takumi-mr/AegisCMS/commit/0daf05d650bf6b604027c59854b1be4f43ea0de9))
* **theme:** let themes carry their own text in locales/ ([#439](https://github.com/takumi-mr/AegisCMS/issues/439)) ([2f29542](https://github.com/takumi-mr/AegisCMS/commit/2f29542280f5379b4410905e323c27eae0166356))
* **theme:** stop bundling the official themes besides default and wordpress-classic ([#441](https://github.com/takumi-mr/AegisCMS/issues/441)) ([e787611](https://github.com/takumi-mr/AegisCMS/commit/e78761164f0a89260cd40833417ae004aa4447ac))

## [0.12.0](https://github.com/takumi-mr/AegisCMS/compare/v0.11.0...v0.12.0) (2026-11-27)


### ⚠ BREAKING CHANGES

* **plugin:** a plugin that adds a script from a path on the site must declare "local_scripts": true in capabilities; without it the host drops the script.
* **plugin:** official-blocks/video and official-blocks/map are removed. Enable official-embeds and use official-embeds/video and official-embeds/openstreetmap instead.

### Features

* **blocks:** add core/widget block to mount static widgets in sandboxed iframes ([#419](https://github.com/takumi-mr/AegisCMS/issues/419)) ([70c93df](https://github.com/takumi-mr/AegisCMS/commit/70c93df0eda181598b9ef1f43998fb2fc1bf7ab4))
* **plugin:** add official-embeds and move video and map blocks out of official-blocks ([#416](https://github.com/takumi-mr/AegisCMS/issues/416)) ([7a7c0c1](https://github.com/takumi-mr/AegisCMS/commit/7a7c0c1782db69553dd2232fec84b5901efe68bf))
* **plugin:** require capabilities.local_scripts for scripts from paths on the site ([#423](https://github.com/takumi-mr/AegisCMS/issues/423)) ([f1b0608](https://github.com/takumi-mr/AegisCMS/commit/f1b0608b4749b9b1bdda78a4e236ed1a44e2c274))
* **plugins:** serve bundled plugin assets and add React/Vue island block templates ([#418](https://github.com/takumi-mr/AegisCMS/issues/418)) ([34ef278](https://github.com/takumi-mr/AegisCMS/commit/34ef278d8e6a9d577fe9ebb24bedfecfdf1e88e7))
* **server:** let embeds wait for cookie consent and allow admin-approved embed hosts ([#420](https://github.com/takumi-mr/AegisCMS/issues/420)) ([fe3c670](https://github.com/takumi-mr/AegisCMS/commit/fe3c6702cbaa0ff6c35aa3c8e112ec4e4d479db2))
* **theme:** allow themes to override the maintenance page via maintenance.html ([#415](https://github.com/takumi-mr/AegisCMS/issues/415)) ([9375dad](https://github.com/takumi-mr/AegisCMS/commit/9375dadcfd5224c2eaf2fad42486dfe5cc9ae920))


### Bug Fixes

* **plugin:** bump the SDK requirement of the island templates on release ([#426](https://github.com/takumi-mr/AegisCMS/issues/426)) ([1c2eb0f](https://github.com/takumi-mr/AegisCMS/commit/1c2eb0fb1f40f6c0e20044810304233b67856130))
* **plugin:** purge the CDN when plugins are switched or their settings change ([#425](https://github.com/takumi-mr/AegisCMS/issues/425)) ([d303879](https://github.com/takumi-mr/AegisCMS/commit/d303879ddb848cbca43c81156bb7457811918f46))
* **server:** never allow the site's own host for generic embeds ([#424](https://github.com/takumi-mr/AegisCMS/issues/424)) ([5710005](https://github.com/takumi-mr/AegisCMS/commit/57100051e64595b5fe95de1cb1dab085404a634a))
* **server:** never serve plugin assets or widgets as unsandboxed documents ([#422](https://github.com/takumi-mr/AegisCMS/issues/422)) ([d0ccaeb](https://github.com/takumi-mr/AegisCMS/commit/d0ccaeb4511f58de040c5d191a52edf71b8b3629))

## [0.11.0](https://github.com/takumi-mr/AegisCMS/compare/v0.10.0...v0.11.0) (2026-11-22)


### Features

* **admin:** add declarative queries list and result preview ([#381](https://github.com/takumi-mr/AegisCMS/issues/381)) ([5f2787e](https://github.com/takumi-mr/AegisCMS/commit/5f2787e386b0d8a19b25d1b5d7d1815feb6eca23))
* **admin:** edit the public URL of each content type in Admin Studio ([#393](https://github.com/takumi-mr/AegisCMS/issues/393)) ([a5a4ded](https://github.com/takumi-mr/AegisCMS/commit/a5a4dede96394179f360669ebc0727fa8267d75f))
* **plugin:** add aegis-wordpress to read WordPress exports and convert posts to blocks ([#396](https://github.com/takumi-mr/AegisCMS/issues/396)) ([af7eb69](https://github.com/takumi-mr/AegisCMS/commit/af7eb691581d82427945f987380c755c692d3815))
* **plugin:** add official-charts plugin for multi-series SVG charts ([#384](https://github.com/takumi-mr/AegisCMS/issues/384)) ([e4bf084](https://github.com/takumi-mr/AegisCMS/commit/e4bf084e8636702498dced5a05f119a9e4af182b))
* **server:** add [theme].latest_types to mix content types in the latest lists ([#391](https://github.com/takumi-mr/AegisCMS/issues/391)) ([1dbaf94](https://github.com/takumi-mr/AegisCMS/commit/1dbaf946b0c00473614b4697ddfd6126e3fea957))
* **server:** add aegis-server import wordpress to import a WordPress export ([#397](https://github.com/takumi-mr/AegisCMS/issues/397)) ([602a0ac](https://github.com/takumi-mr/AegisCMS/commit/602a0acaa46479e1b30b73653e7d795c1ac660e7))
* **server:** add per-content password protection and wordpress migration support ([#410](https://github.com/takumi-mr/AegisCMS/issues/410)) ([130be77](https://github.com/takumi-mr/AegisCMS/commit/130be77ef5c680e960bedd6390d0d7f76d472783))
* **server:** add schema-level public_path for article and custom type URLs ([#383](https://github.com/takumi-mr/AegisCMS/issues/383)) ([fb7f36b](https://github.com/takumi-mr/AegisCMS/commit/fb7f36b6ff68e1bcec4a9c31be5eb7ff3e9136ae))
* **server:** import WordPress comments and old-URL redirects ([#398](https://github.com/takumi-mr/AegisCMS/issues/398)) ([589be9a](https://github.com/takumi-mr/AegisCMS/commit/589be9a98544a13978e229e3e871f78ef5a9903a))
* **theme-builder:** warn about hard-coded /articles links in themes ([#392](https://github.com/takumi-mr/AegisCMS/issues/392)) ([081d8f0](https://github.com/takumi-mr/AegisCMS/commit/081d8f0c2f7626367098fbc17f52c61a99fe4e97))
* **theme:** add the app-shell sample theme (toolbar, side menu and FAB without JavaScript) ([#401](https://github.com/takumi-mr/AegisCMS/issues/401)) ([65bb2db](https://github.com/takumi-mr/AegisCMS/commit/65bb2db4c6fb36d3db45211a5cebb4621f377b11))
* **theme:** add the WordPress Classic starter theme and theme import-wordpress ([#399](https://github.com/takumi-mr/AegisCMS/issues/399)) ([d514069](https://github.com/takumi-mr/AegisCMS/commit/d514069be032d6a5e85fbce0a03a50cf03a8ba0a))


### Bug Fixes

* **core:** shorten the MySQL purchases index to fit utf8mb4's key limit ([#413](https://github.com/takumi-mr/AegisCMS/issues/413)) ([ed6a524](https://github.com/takumi-mr/AegisCMS/commit/ed6a52419899007a7576e102109716d418cdd09c))
* **core:** update url to 2.5.9 for RUSTSEC-2026-0592 ([#404](https://github.com/takumi-mr/AegisCMS/issues/404)) ([472a93c](https://github.com/takumi-mr/AegisCMS/commit/472a93c3c63be8c84a798756cdd1c90c6d92dc0f))
* **notify:** update lettre to 0.11.24 for six SMTP advisories ([#385](https://github.com/takumi-mr/AegisCMS/issues/385)) ([982029e](https://github.com/takumi-mr/AegisCMS/commit/982029e77aa54d9cb73e1ebc9461c75805ec2948))
* **plugin:** keep pointer provenance in the SDK allocation registry ([#409](https://github.com/takumi-mr/AegisCMS/issues/409)) ([3780e3c](https://github.com/takumi-mr/AegisCMS/commit/3780e3cc1b2bd46d4b9ecfd34d9f7b126ce47d2a))
* **runtime:** update wasmtime to 50.0.2 for eight advisories ([#386](https://github.com/takumi-mr/AegisCMS/issues/386)) ([cd16e65](https://github.com/takumi-mr/AegisCMS/commit/cd16e657c73f6d2c5b55bf79c214668aa2c56cca))
* **schema:** align OpenAPI spec with live endpoints and add contract tests ([#379](https://github.com/takumi-mr/AegisCMS/issues/379)) ([e529d91](https://github.com/takumi-mr/AegisCMS/commit/e529d91b598d3363d07bf56cd83d39a2453d5ac0))
* **server:** update sqlx to 0.9.1 and libsqlite3-sys to 0.40 for RUSTSEC-2026-0459 ([#387](https://github.com/takumi-mr/AegisCMS/issues/387)) ([083d4d0](https://github.com/takumi-mr/AegisCMS/commit/083d4d0b6a6f7eb44f26d05f394a7b4cf4a628b6))
* **theme-builder:** list included templates as parts on the theme dev index ([#402](https://github.com/takumi-mr/AegisCMS/issues/402)) ([09f30f6](https://github.com/takumi-mr/AegisCMS/commit/09f30f64147c8745499fa746c398ad06b723c216))
* **theme-builder:** show included templates as parts in the sample list ([#403](https://github.com/takumi-mr/AegisCMS/issues/403)) ([c0bdc95](https://github.com/takumi-mr/AegisCMS/commit/c0bdc951a707b2d962a030c8ae25e171501d08bb))


### Refactoring

* **core:** replace chrono with jiff across all crates ([#389](https://github.com/takumi-mr/AegisCMS/issues/389)) ([18da897](https://github.com/takumi-mr/AegisCMS/commit/18da897a1248d2c046445b04c149ed228b03bb85))
* **db:** replace chrono-tz with jiff time zones and remove chrono ([#390](https://github.com/takumi-mr/AegisCMS/issues/390)) ([24e10a9](https://github.com/takumi-mr/AegisCMS/commit/24e10a902af67cc8a8c037e7780e1f5e04f7d4ad))

## [0.10.0](https://github.com/takumi-mr/AegisCMS/compare/v0.9.0...v0.10.0) (2026-11-15)


### ⚠ BREAKING CHANGES

* **runtime:** values saved by earlier versions under {kv_namespace}:{key} are no longer read. Plugin KV is cache-like data and starts empty.

### Features

* **server:** add [mcp] enabled to turn off the MCP server and its OAuth ([#377](https://github.com/takumi-mr/AegisCMS/issues/377)) ([8f528bc](https://github.com/takumi-mr/AegisCMS/commit/8f528bc9b6b371778711b74f606f6b54ddcffa84))
* **server:** add a built-in MCP server that reads content and saves drafts ([#370](https://github.com/takumi-mr/AegisCMS/issues/370)) ([2d5043a](https://github.com/takumi-mr/AegisCMS/commit/2d5043a111a764addf2148ea3bf841fa324a4e32))
* **server:** add an OAuth 2.1 authorization server for MCP clients ([#371](https://github.com/takumi-mr/AegisCMS/issues/371)) ([1eb1d7e](https://github.com/takumi-mr/AegisCMS/commit/1eb1d7e898bf2f148f3cffb2faa2bec8fab1d782))
* **server:** add MCP tools for comments, reviews, orders and members ([#376](https://github.com/takumi-mr/AegisCMS/issues/376)) ([03004a4](https://github.com/takumi-mr/AegisCMS/commit/03004a4cd2077ca7ba43e881092d5bb6d2da4bf0))
* **server:** add MCP tools for review, tags, media, publishing and deleting ([#372](https://github.com/takumi-mr/AegisCMS/issues/372)) ([3ca5e92](https://github.com/takumi-mr/AegisCMS/commit/3ca5e92c1cf37aba03dfc1260d549992bf3a18aa))
* **server:** add OAuth refresh tokens for MCP clients ([#374](https://github.com/takumi-mr/AegisCMS/issues/374)) ([7b4b4bf](https://github.com/takumi-mr/AegisCMS/commit/7b4b4bf351eae4a00db146595c334b2a4582fbea))
* **server:** let single sign-on accounts allow MCP clients ([#375](https://github.com/takumi-mr/AegisCMS/issues/375)) ([76d899d](https://github.com/takumi-mr/AegisCMS/commit/76d899d45ad876121eef59f7ef9d4c19e88dafd4))


### Bug Fixes

* **auth:** close 2FA challenge races and TOTP replay, and rate-limit member logins ([#355](https://github.com/takumi-mr/AegisCMS/issues/355)) ([6c8ce3d](https://github.com/takumi-mr/AegisCMS/commit/6c8ce3d5225b18cf2745536f8bf0c81399448cbf))
* **plugin-builder:** stop other sites from writing files and starting builds on the dev servers ([#358](https://github.com/takumi-mr/AegisCMS/issues/358)) ([cb5c985](https://github.com/takumi-mr/AegisCMS/commit/cb5c9857375a8ac0dbedd4720f1d074131de45b1))
* **plugin:** inherit workspace lints in plugins and templates ([#378](https://github.com/takumi-mr/AegisCMS/issues/378)) ([1ad333b](https://github.com/takumi-mr/AegisCMS/commit/1ad333ba8c287e21d0eb908431a06e9504bf87ea))
* **runtime:** isolate plugin KV by plugin name instead of the self-declared kv_namespace ([#359](https://github.com/takumi-mr/AegisCMS/issues/359)) ([4941090](https://github.com/takumi-mr/AegisCMS/commit/49410902245d946105ae17d05a6766af05925f69))
* **server:** leave the OAuth pages out of the namespace renaming ([#373](https://github.com/takumi-mr/AegisCMS/issues/373)) ([42f5487](https://github.com/takumi-mr/AegisCMS/commit/42f5487fe486d3c1732c20d81a4ceeb579f6224d))
* **server:** refuse unknown statuses, answer duplicate slugs with 409, keep the status on update ([#369](https://github.com/takumi-mr/AegisCMS/issues/369)) ([b550a68](https://github.com/takumi-mr/AegisCMS/commit/b550a687091d936dce498529a3b8219448d05541))

## [0.9.0](https://github.com/takumi-mr/AegisCMS/compare/v0.8.0...v0.9.0) (2026-11-14)


### Features

* **admin:** preview a saved version and diff it against the editor ([#340](https://github.com/takumi-mr/AegisCMS/issues/340)) ([52224a6](https://github.com/takumi-mr/AegisCMS/commit/52224a62bff439aa59e925bcbff396fb92f6229f))
* **server:** embed Admin Studio in the binary (feature embed-admin) ([#352](https://github.com/takumi-mr/AegisCMS/issues/352)) ([cbfc470](https://github.com/takumi-mr/AegisCMS/commit/cbfc4705492eb7182dc4dcbff2a5cb3a7eb0368b))
* **server:** expand env: values in every config field at load time ([#343](https://github.com/takumi-mr/AegisCMS/issues/343)) ([2d2dadc](https://github.com/takumi-mr/AegisCMS/commit/2d2dadc625e60d5dbc1b5e7eae0cf535c7dc95f1))


### Bug Fixes

* **admin:** show "Saved!" only after the save has finished and the editor is refreshed ([#354](https://github.com/takumi-mr/AegisCMS/issues/354)) ([a5c8e8d](https://github.com/takumi-mr/AegisCMS/commit/a5c8e8da60bc74cec0b065a08990905f0b58c0eb))
* **auth:** update rsa to 0.10 (RUSTSEC-2023-0071) ([#349](https://github.com/takumi-mr/AegisCMS/issues/349)) ([20d90dd](https://github.com/takumi-mr/AegisCMS/commit/20d90dd39d451165d4877d4632db5a4d84beed8f))
* **core:** replace serde_yaml with serde-saphyr and update jsonwebtoken to 12 ([#348](https://github.com/takumi-mr/AegisCMS/issues/348)) ([a583b3b](https://github.com/takumi-mr/AegisCMS/commit/a583b3be047c86c125a246dd01b3ffcb41c37243))
* **runtime:** validate guest pointers and lengths before allocating; forbid unsafe_code; add cargo-audit and Miri to CI ([#347](https://github.com/takumi-mr/AegisCMS/issues/347)) ([057c7ad](https://github.com/takumi-mr/AegisCMS/commit/057c7ad9d1dfc3de7241a3c7759cca1fdba5557a))
* **server:** apply the namespace to article HTML in Atom feeds and JSON APIs ([#345](https://github.com/takumi-mr/AegisCMS/issues/345)) ([8aaca2b](https://github.com/takumi-mr/AegisCMS/commit/8aaca2bcb6b5870e5b8e42e329b671fb1fa1b9e6))
* **server:** refuse uploads that browsers run as scripts and sandbox them when served ([#351](https://github.com/takumi-mr/AegisCMS/issues/351)) ([6f3cc0c](https://github.com/takumi-mr/AegisCMS/commit/6f3cc0c9317bceb85ea906d4baa41894df92958d))
* **server:** run startup on a 16 MB stack thread to avoid the debug-build overflow ([#353](https://github.com/takumi-mr/AegisCMS/issues/353)) ([58fb91e](https://github.com/takumi-mr/AegisCMS/commit/58fb91ef1eefb08bfa11c7814673321b0b7f2058))
* **server:** stop the link checker from reaching internal addresses through redirects or DNS ([#350](https://github.com/takumi-mr/AegisCMS/issues/350)) ([95b0d84](https://github.com/takumi-mr/AegisCMS/commit/95b0d84ad6e7e90432e575a0547337acab60d0ff))

## [0.8.0](https://github.com/takumi-mr/AegisCMS/compare/v0.7.0...v0.8.0) (2026-11-12)


### Features

* **admin:** display core version in header and attach auth token to health check ([#335](https://github.com/takumi-mr/AegisCMS/issues/335)) ([204d269](https://github.com/takumi-mr/AegisCMS/commit/204d269152cf19b2e43aa1d3e49563de470759b6))


### Bug Fixes

* **admin:** resolve badge layout breaking on mobile screens ([#337](https://github.com/takumi-mr/AegisCMS/issues/337)) ([48c4385](https://github.com/takumi-mr/AegisCMS/commit/48c4385a6fdd02cae0793f7de090e8a0aa6bf8e7))
* **core:** let release-please tag a root-only release PR ([#334](https://github.com/takumi-mr/AegisCMS/issues/334)) ([32ebbab](https://github.com/takumi-mr/AegisCMS/commit/32ebbab4956e58d98ed2550624625c5d57622887))

## [0.7.0](https://github.com/takumi-mr/AegisCMS/compare/v0.6.0...v0.7.0) (2026-11-12)


### Features

* **server:** add API tokens so agents need not hold the password ([#329](https://github.com/takumi-mr/AegisCMS/issues/329)) ([61c6532](https://github.com/takumi-mr/AegisCMS/commit/61c65322097cbf1cf2d803cba7455493c86b2be8))


### Bug Fixes

* **server:** stop spoofed X-Forwarded-For from locking other IPs; add CLI unlock ([#330](https://github.com/takumi-mr/AegisCMS/issues/330)) ([a792a02](https://github.com/takumi-mr/AegisCMS/commit/a792a02a1568540aeebdc4be617a11aaf8fe3371))

## [0.6.0](https://github.com/takumi-mr/AegisCMS/compare/v0.5.0...v0.6.0) (2026-11-10)


### ⚠ BREAKING CHANGES

* **cache:** with provider = "cloudflare" the Surrogate-Key header is no longer sent, and with "fastly" Cache-Tag is not. Use provider = "none" (or "webhook") to keep both.
* **server:** a browser app on another origin (Admin Studio served from a different domain, a headless client with a token) must be listed in [server].cors_origins, or set it to ["*"].
* **server:** style="" attributes in theme templates, plugin output, and core/html blocks (including inside the sandbox iframe) no longer apply. Use a class with inline_style / a stylesheet / extra_css, or strict_csp = "off" / "report-only".
* **server:** a <style> written directly in a theme template, or by a user in a core/html block (normal mode), no longer applies. Wrap it in inline_style, load a stylesheet, or use strict_csp = "off" / "report-only".
* **server:** public pages no longer allow inline scripts unless a trusted source (a plugin's scripts or {{ inline_script() }}) emitted them. A theme's own inline <script> and on* attributes stop working. Serve scripts as files, use inline_script(), or set [security].strict_csp = "off" (or "report-only" to check).
* **plugin:** PLUGIN_ABI_VERSION is 2. A <script> written into extra_head, prepend_content or append_content is removed; use PageRenderContext.scripts. official-mermaid script_url is limited to a path on the site or cdn.jsdelivr.net, and a <script> in official-ads custom_head_code no longer works.
* **plugin:** Mermaid diagrams moved to official-mermaid. A site that lists only official-code-enhancer in [plugins].enabled must add official-mermaid to keep its diagrams. config/default.toml enables both.

### Features

* **admin:** add full-screen and new-window views to the editor preview ([#289](https://github.com/takumi-mr/AegisCMS/issues/289)) ([b8289b1](https://github.com/takumi-mr/AegisCMS/commit/b8289b1b40f41df15101712d9d85e6da31e38da2))
* **admin:** preview an article as a guest or a member of a level ([#295](https://github.com/takumi-mr/AegisCMS/issues/295)) ([4340720](https://github.com/takumi-mr/AegisCMS/commit/43407209bb17ad109f2da60288e568ccb63e8dd0))
* **auth:** add reviewer role for editorial workflows ([#328](https://github.com/takumi-mr/AegisCMS/issues/328)) ([ab25fea](https://github.com/takumi-mr/AegisCMS/commit/ab25fea527fadac8a1a07b8f598943834aaf7272))
* **cache:** send only the tag header the CDN provider uses ([#316](https://github.com/takumi-mr/AegisCMS/issues/316)) ([fb54738](https://github.com/takumi-mr/AegisCMS/commit/fb54738f79044d4d7ffd741255839aa0537cf920))
* **core:** add GFM task lists and document that core stays within GitHub's syntax ([#283](https://github.com/takumi-mr/AegisCMS/issues/283)) ([d8b6af9](https://github.com/takumi-mr/AegisCMS/commit/d8b6af91e5bb8d2279dfaa6709c63fa79dfe67b3))
* **core:** add GitHub-style footnotes ([^1] and [^1]: text) ([#287](https://github.com/takumi-mr/AegisCMS/issues/287)) ([03cc93a](https://github.com/takumi-mr/AegisCMS/commit/03cc93a9af4f587ea6f1281180c1126d8d130a27))
* **core:** add member access levels (levels, a member level, may_view and a grant API) ([#291](https://github.com/takumi-mr/AegisCMS/issues/291)) ([d46b805](https://github.com/takumi-mr/AegisCMS/commit/d46b805057b06730b90bfee955a9c8aefbf58e71))
* **core:** add the members-only break (core/paywall, &lt;!-- paywall --&gt;) ([#294](https://github.com/takumi-mr/AegisCMS/issues/294)) ([20c8d88](https://github.com/takumi-mr/AegisCMS/commit/20c8d881a948e85bd280e016556d37f8760a0ed5))
* **plugin:** add official-blocks/figure for an image with a caption ([#284](https://github.com/takumi-mr/AegisCMS/issues/284)) ([ee867ad](https://github.com/takumi-mr/AegisCMS/commit/ee867adcf3134a0d6eb93a7f8fa419bc38564b07))
* **plugin:** add official-blocks/rating with schema.org Review microdata ([#288](https://github.com/takumi-mr/AegisCMS/issues/288)) ([15ceef9](https://github.com/takumi-mr/AegisCMS/commit/15ceef9b4617e4d1b8d322f360eb2f5f5535654c))
* **plugin:** add official-clarity for Microsoft Clarity heatmaps and recordings ([#297](https://github.com/takumi-mr/AegisCMS/issues/297)) ([246fe7b](https://github.com/takumi-mr/AegisCMS/commit/246fe7b3430067d3f8c04c62db4f181f374ae2df))
* **plugin:** add official-plantuml to draw PlantUML diagrams ([#281](https://github.com/takumi-mr/AegisCMS/issues/281)) ([174a72e](https://github.com/takumi-mr/AegisCMS/commit/174a72e38df03012ef93246b10a27b0b5fa41e4d))
* **plugin:** add structured script injection (ABI 2) and drop raw scripts from plugin HTML ([#301](https://github.com/takumi-mr/AegisCMS/issues/301)) ([0a19398](https://github.com/takumi-mr/AegisCMS/commit/0a19398e52b62eed21d0a141a7c10af41058b7ae))
* **plugin:** add timeline, chat, tabs, stats and definition-list to official-blocks ([#286](https://github.com/takumi-mr/AegisCMS/issues/286)) ([09b8864](https://github.com/takumi-mr/AegisCMS/commit/09b8864402bcd5af760dcb8370e92feabae8afe7))
* **plugin:** align AssemblyScript and TinyGo SDKs, templates and examples with ABI 2 ([#322](https://github.com/takumi-mr/AegisCMS/issues/322)) ([5c22976](https://github.com/takumi-mr/AegisCMS/commit/5c229768c852f8ec03e5fb4e327ad35a9d20d14f))
* **plugin:** refetch link embeds from a Refresh button or when the URL is edited ([#282](https://github.com/takumi-mr/AegisCMS/issues/282)) ([ec6d15d](https://github.com/takumi-mr/AegisCMS/commit/ec6d15defe5db27fab7eb25f6d6bd68e5b6f48dd))
* **plugin:** split Mermaid out of official-code-enhancer into official-mermaid ([#279](https://github.com/takumi-mr/AegisCMS/issues/279)) ([7104a19](https://github.com/takumi-mr/AegisCMS/commit/7104a1931ad546e407d3b004546df3dca26e4edc))
* **server:** add a strict CSP for the public pages ([security].strict_csp) ([#303](https://github.com/takumi-mr/AegisCMS/issues/303)) ([c8bfe7e](https://github.com/takumi-mr/AegisCMS/commit/c8bfe7ee64bb9e013d5561e25c6ef428e954a16f))
* **server:** declarative queries for aggregates and filtered lists ([#319](https://github.com/takumi-mr/AegisCMS/issues/319)) ([4a996e5](https://github.com/takumi-mr/AegisCMS/commit/4a996e568c07446c3fb6360050959e8bd4f3474b))
* **server:** drop 'unsafe-inline' from style-src on the public pages ([#306](https://github.com/takumi-mr/AegisCMS/issues/306)) ([a47af20](https://github.com/takumi-mr/AegisCMS/commit/a47af20b856f901cee45ee4e8455ef02dd0291b4))
* **server:** gate articles and pages by member level on the public site ([#292](https://github.com/takumi-mr/AegisCMS/issues/292)) ([292dd21](https://github.com/takumi-mr/AegisCMS/commit/292dd215062c9be9f8b50fb543186ee5d6bf7ff6))
* **server:** keep restricted article bodies out of feeds, search, lists and APIs ([#293](https://github.com/takumi-mr/AegisCMS/issues/293)) ([a596e04](https://github.com/takumi-mr/AegisCMS/commit/a596e0481c642854d6cf338f71153b3f4dd6331f))
* **server:** make the strict CSP the default and drop inline styles from Admin Studio ([#304](https://github.com/takumi-mr/AegisCMS/issues/304)) ([acca517](https://github.com/takumi-mr/AegisCMS/commit/acca517f936d5c5f6fcb9785f412c6d83fe14aea))
* **server:** prepare query columns on migrate and reset them after restore ([#320](https://github.com/takumi-mr/AegisCMS/issues/320)) ([3a39e41](https://github.com/takumi-mr/AegisCMS/commit/3a39e41c48f4dcb07f616f94ed39666042e4490b))
* **server:** restrict CORS to public reads unless an origin is listed ([#312](https://github.com/takumi-mr/AegisCMS/issues/312)) ([11b02fc](https://github.com/takumi-mr/AegisCMS/commit/11b02fc5c890ca77e04a19d68eaa779cf0c884aa))
* **server:** sell single articles with Stripe Checkout ([#325](https://github.com/takumi-mr/AegisCMS/issues/325)) ([55fdc7f](https://github.com/takumi-mr/AegisCMS/commit/55fdc7f177aecd045ffbc98aa62532e87fc89538))
* **server:** serve Admin Studio with script-src 'self' and load the preview page from a URL ([#299](https://github.com/takumi-mr/AegisCMS/issues/299)) ([c1367ea](https://github.com/takumi-mr/AegisCMS/commit/c1367ea3dc593ce8136ab72ddda99a79438c92f1))
* **server:** serve the built-in scripts as files so no template needs 'unsafe-inline' ([#302](https://github.com/takumi-mr/AegisCMS/issues/302)) ([e6ed595](https://github.com/takumi-mr/AegisCMS/commit/e6ed595c7a0dfa03dbc97b4460d8d0d85f4eed31))
* **server:** stop allowing style="" attributes on the public pages ([#308](https://github.com/takumi-mr/AegisCMS/issues/308)) ([93c7d35](https://github.com/takumi-mr/AegisCMS/commit/93c7d3570849ba3fb28d684614fbeabffc933bf2))
* **server:** subscriptions, admin purchase tools and the account page ([#326](https://github.com/takumi-mr/AegisCMS/issues/326)) ([890a00b](https://github.com/takumi-mr/AegisCMS/commit/890a00bd5e9ff2e298974f03b9cb03a8bdb24b69))
* **theme-builder:** preview declarative queries with samples/queries.json ([#323](https://github.com/takumi-mr/AegisCMS/issues/323)) ([8e3f285](https://github.com/takumi-mr/AegisCMS/commit/8e3f285202ba8c06e188861ec7215525f53e8bb7))
* **theme-builder:** run the theme dev server's previews under the strict CSP ([#307](https://github.com/takumi-mr/AegisCMS/issues/307)) ([a375910](https://github.com/takumi-mr/AegisCMS/commit/a375910f8698f1460f820231d0bbedbf9c08b941))
* **theme:** serve the default theme's fonts itself and let a theme declare its CSP hosts ([#305](https://github.com/takumi-mr/AegisCMS/issues/305)) ([5546b7b](https://github.com/takumi-mr/AegisCMS/commit/5546b7bc9a43707fd724a1e10aaef6284b5171f1))


### Bug Fixes

* **db:** ensure idempotent test cleanup across migrations and resolve clippy warnings ([#324](https://github.com/takumi-mr/AegisCMS/issues/324)) ([6324463](https://github.com/takumi-mr/AegisCMS/commit/6324463c5ada3d8a141b5c9f1e28b1d12f88d363))
* **server:** drop 'unsafe-eval' from the default Content-Security-Policy ([#298](https://github.com/takumi-mr/AegisCMS/issues/298)) ([17600e6](https://github.com/takumi-mr/AegisCMS/commit/17600e6af189c2058dfa267e1bb8c52397b25b4a))
* **server:** reject an access level that is not in [members].levels when saving content ([#296](https://github.com/takumi-mr/AegisCMS/issues/296)) ([8b9cde9](https://github.com/takumi-mr/AegisCMS/commit/8b9cde9053e450c6c4327868b9d5ecd7949f3206))


### Performance

* **server:** cut the cost of the strict CSP on page rendering ([#314](https://github.com/takumi-mr/AegisCMS/issues/314)) ([2bb7912](https://github.com/takumi-mr/AegisCMS/commit/2bb7912316c39c506a14f398eeee8949f1d9354c))


### Refactoring

* **server:** keep 'unsafe-inline' out of the default CSP constant ([#309](https://github.com/takumi-mr/AegisCMS/issues/309)) ([79f6b6f](https://github.com/takumi-mr/AegisCMS/commit/79f6b6f50ace4ef9a4f9886e7f0c7535794f4682))

## [0.5.0](https://github.com/takumi-mr/AegisCMS/compare/v0.4.0...v0.5.0) (2026-11-07)


### Features

* **core:** add a repeating list field to plugin blocks ([#270](https://github.com/takumi-mr/AegisCMS/issues/270)) ([45734fe](https://github.com/takumi-mr/AegisCMS/commit/45734fe00b5e13e7f15ce7cfb5b2b40d386d5b57))
* **core:** create and update the system tables with sqlx migrations ([#274](https://github.com/takumi-mr/AegisCMS/issues/274)) ([3741219](https://github.com/takumi-mr/AegisCMS/commit/3741219a4f650caa2fc2dc044b4eda64ec043091))
* **core:** drop custom fields that do not match the schema on restore, with a warning ([#273](https://github.com/takumi-mr/AegisCMS/issues/273)) ([0c93538](https://github.com/takumi-mr/AegisCMS/commit/0c935385658d5f993ecd51c8e19130d75b9cdbf0))
* **members:** let members set a profile picture and show it in the forum and reviews ([#263](https://github.com/takumi-mr/AegisCMS/issues/263)) ([12c81b7](https://github.com/takumi-mr/AegisCMS/commit/12c81b7f5a391ca61e11de62b217322f66e0c442))
* **plugin:** add audio, file download and map blocks to official-blocks ([#268](https://github.com/takumi-mr/AegisCMS/issues/268)) ([7e9a3c5](https://github.com/takumi-mr/AegisCMS/commit/7e9a3c5c293ca4bf479aa8bf9ad622d5c2c461cd))
* **plugin:** add gallery, faq, steps and image-with-text blocks to official-blocks ([#269](https://github.com/takumi-mr/AegisCMS/issues/269)) ([38e26cc](https://github.com/takumi-mr/AegisCMS/commit/38e26ccf6c5f324ff4787d5cb09d7a2bfe1c9153))
* **plugin:** use list fields for gallery, faq and steps, and add a columns block ([#271](https://github.com/takumi-mr/AegisCMS/issues/271)) ([61cd309](https://github.com/takumi-mr/AegisCMS/commit/61cd30929c75d113bae071765216a9121755b8e3))
* **server:** expose the on-render-page result cache stats in /metrics ([#261](https://github.com/takumi-mr/AegisCMS/issues/261)) ([65b148d](https://github.com/takumi-mr/AegisCMS/commit/65b148df830809fc56cecebe40ab4f7818e4c8c5))


### Bug Fixes

* **admin:** name the list item controls by item number ([#272](https://github.com/takumi-mr/AegisCMS/issues/272)) ([02efea9](https://github.com/takumi-mr/AegisCMS/commit/02efea9eb422f40116240c01eef8718284b3a6c4))
* **core:** return boolean custom fields as true/false on SQLite too ([#277](https://github.com/takumi-mr/AegisCMS/issues/277)) ([a42697b](https://github.com/takumi-mr/AegisCMS/commit/a42697b785fc9ec055e5854ee098ac739765721a))
* **server:** page the forum threads and posts in the database, and add a forum benchmark ([#266](https://github.com/takumi-mr/AegisCMS/issues/266)) ([25f54b0](https://github.com/takumi-mr/AegisCMS/commit/25f54b08db9fa13d6b3c04ee4c1a258982af55b1))

## [0.4.0](https://github.com/takumi-mr/AegisCMS/compare/v0.3.0...v0.4.0) (2026-11-05)


### ⚠ BREAKING CHANGES

* **server:** [forum].allow_anonymous is replaced by [forum].posting, a category's is_private is replaced by visibility (public / members / staff), and threads and posts have author_kind. Old databases need the SQL in docs/members.md; old backups are restored with the same meaning.
* **core:** [commerce.customers] is now [members] (default disabled, with its own public_url), /api/v1/customers/* is /api/v1/members/*, _aegis_customers is _aegis_members, customer_id is member_id, the session token prefix and the cookie change (everyone is signed out), and audit actions and notification templates are member.*. Old backups can still be restored. See docs/members.md.
* **db:** a database created by v0.3.x or older is no longer upgraded when the server starts. The system tables (users, orders, forum, publications) get every column from CREATE TABLE; the ALTER TABLE blocks that added columns to old tables, and the back-fill of the publication columns, are removed (about 540 lines, three times over for SQLite, PostgreSQL and MySQL). init() now checks that the columns an older version lacked are there (SELECT ... LIMIT 0) and, if not, stops with a message that names the way out: start v0.3.x once so it upgrades the database, `task dump`, then `task restore` with this version. Content tables get the same check for unpublish_at.
* **server:** POST/PUT /api/v1/contents/{type} take the schema's custom fields under `fields` (`{"title": "...", "fields": {"excerpt": "..."}}`) instead of at the top level, so a write and a read have the same shape. A top-level key that is not a standard field is refused with 400 (`unknown field`) instead of being dropped silently, so a client still using the old form fails loudly.
* **db:** the _aegis_migrations table is no longer created or written. It was never read; it only recorded when each schema was last applied. An existing table is left in place and can be dropped.
* **server:** plugin HTTP requests to ports other than 80/443/8080 or to internal IP addresses are now refused, and redirects are followed (with the allowed domains checked on every hop) instead of being returned as 3xx.

### Features

* add i18n support to plugin-builder and theme-builder ([#255](https://github.com/takumi-mr/AegisCMS/issues/255)) ([1728d59](https://github.com/takumi-mr/AegisCMS/commit/1728d59c45b0126f77c125e854a8b3111d00f008))
* **admin:** add open source licenses section to settings and root LICENSE ([#251](https://github.com/takumi-mr/AegisCMS/issues/251)) ([dce416a](https://github.com/takumi-mr/AegisCMS/commit/dce416a63969798b638854eb826fea4c1810ff41))
* **admin:** add the Customers screen to Admin Studio ([#249](https://github.com/takumi-mr/AegisCMS/issues/249)) ([b6eede6](https://github.com/takumi-mr/AegisCMS/commit/b6eede6635d8bfd71b188f4e7499370109c6bb18))
* **admin:** add the Reviews screen to Admin Studio ([#250](https://github.com/takumi-mr/AegisCMS/issues/250)) ([dac7155](https://github.com/takumi-mr/AegisCMS/commit/dac7155558649be4a764bb045a741a1d3552520c))
* **admin:** edit schema fields without a dedicated input in the editors ([#229](https://github.com/takumi-mr/AegisCMS/issues/229)) ([ccd4e63](https://github.com/takumi-mr/AegisCMS/commit/ccd4e63b01e11274cb10093e492e35040a1bc0f4))
* **admin:** show forum activity on the member detail and a member badge in forum moderation ([#258](https://github.com/takumi-mr/AegisCMS/issues/258)) ([611affa](https://github.com/takumi-mr/AegisCMS/commit/611affabc87de9d3f8e467a8b338e73acb56d9bd))
* **admin:** show the Members tab without the shop and add member and category screenshots ([#260](https://github.com/takumi-mr/AegisCMS/issues/260)) ([8f7f6d5](https://github.com/takumi-mr/AegisCMS/commit/8f7f6d53d61733f43794709307c10d968d0601a3))
* **ast:** render inline images (badges) and turn URL-only paragraphs into link cards ([#225](https://github.com/takumi-mr/AegisCMS/issues/225)) ([4680c43](https://github.com/takumi-mr/AegisCMS/commit/4680c433a29a2af2a0b99ce2d354c07b10dce91c))
* **commerce:** add customer password reset and end sessions on suspend and password change ([#246](https://github.com/takumi-mr/AegisCMS/issues/246)) ([79e4257](https://github.com/takumi-mr/AegisCMS/commit/79e4257b13cae81f263c3175dcc74f99536ffcf3))
* **commerce:** add email address confirmation for customers ([#247](https://github.com/takumi-mr/AegisCMS/issues/247)) ([d75fc18](https://github.com/takumi-mr/AegisCMS/commit/d75fc188122f055766578e57234495858aac4059))
* **commerce:** add the [commerce.customers] settings ([#243](https://github.com/takumi-mr/AegisCMS/issues/243)) ([f3a7544](https://github.com/takumi-mr/AegisCMS/commit/f3a75443c03f21a8a4632001f9c50a0eea243e02))
* **commerce:** add the customer account pages and cookie sessions ([#244](https://github.com/takumi-mr/AegisCMS/issues/244)) ([4a1b650](https://github.com/takumi-mr/AegisCMS/commit/4a1b650dd0de52c8c5460f19aabbf5c38616b7fd))
* **commerce:** add the review section to the product page ([#245](https://github.com/takumi-mr/AegisCMS/issues/245)) ([1ccb5b1](https://github.com/takumi-mr/AegisCMS/commit/1ccb5b1929425c13d8c1132be79d9e291b3b23b6))
* **commerce:** let a customer delete their account ([#248](https://github.com/takumi-mr/AegisCMS/issues/248)) ([7c1bf31](https://github.com/takumi-mr/AegisCMS/commit/7c1bf31617b5c8b4bfc68db6d68295bf2182a723))
* **db:** resolve relations from published records only ([#235](https://github.com/takumi-mr/AegisCMS/issues/235)) ([13fca37](https://github.com/takumi-mr/AegisCMS/commit/13fca37d3070c2b03a1c7d005d33aed6c43c66e8))
* **headless:** add the headless delivery crate ([#236](https://github.com/takumi-mr/AegisCMS/issues/236)) ([363295e](https://github.com/takumi-mr/AegisCMS/commit/363295e3a1de69d8bf199e6eab43027bd137cda0))
* **headless:** publish an OpenAPI for the delivery API and finish its docs ([#238](https://github.com/takumi-mr/AegisCMS/issues/238)) ([863b84c](https://github.com/takumi-mr/AegisCMS/commit/863b84c416958687f33afba214750b4f84e176a8))
* **members:** add a public name (nickname) to the member account ([#256](https://github.com/takumi-mr/AegisCMS/issues/256)) ([eb5543b](https://github.com/takumi-mr/AegisCMS/commit/eb5543b5814d4d53716e453d5c9702d907e35b76))
* **schema:** add a public flag to schema fields ([#234](https://github.com/takumi-mr/AegisCMS/issues/234)) ([6016e7e](https://github.com/takumi-mr/AegisCMS/commit/6016e7e26749ad69d18ceb62cb4e8fd8144af3da))
* **schema:** make category_id a built-in field on every content type ([#228](https://github.com/takumi-mr/AegisCMS/issues/228)) ([e0be161](https://github.com/takumi-mr/AegisCMS/commit/e0be16139021e06ffab3c5bcb2c17648573304e9))
* **server:** let members post in the forum and limit categories to members or staff ([#257](https://github.com/takumi-mr/AegisCMS/issues/257)) ([be66613](https://github.com/takumi-mr/AegisCMS/commit/be66613111cb1552589639e53a47018120872701))
* **server:** oEmbed provider, stricter plugin network policy and official-link-embed ([#226](https://github.com/takumi-mr/AegisCMS/issues/226)) ([a907365](https://github.com/takumi-mr/AegisCMS/commit/a9073653879b7f484d7036c6c6055521ce8addd4))
* **server:** review changes to published content while the live version stays ([#227](https://github.com/takumi-mr/AegisCMS/issues/227)) ([51a0321](https://github.com/takumi-mr/AegisCMS/commit/51a03210db340bfcb422885069b2067aae9e20c0))
* **server:** serve the headless delivery API ([#237](https://github.com/takumi-mr/AegisCMS/issues/237)) ([48634f5](https://github.com/takumi-mr/AegisCMS/commit/48634f5fb8aea895412eda87932d1208da57742b))


### Bug Fixes

* **admin:** wait for a product's extra fields before saving, and test the category_id migration ([#232](https://github.com/takumi-mr/AegisCMS/issues/232)) ([15ebb14](https://github.com/takumi-mr/AegisCMS/commit/15ebb1499b732d7eff516a8f7a8d3495990bbce5))
* **server:** run the tests that share a real database one at a time ([#230](https://github.com/takumi-mr/AegisCMS/issues/230)) ([e5021e6](https://github.com/takumi-mr/AegisCMS/commit/e5021e6f3410f5e4424f69e6a3816164dc77e0e8))


### Performance

* **db:** filter published lists by tag in SQL and drop the legacy slow path ([#222](https://github.com/takumi-mr/AegisCMS/issues/222)) ([e28ed60](https://github.com/takumi-mr/AegisCMS/commit/e28ed60bb166e4e0b1044ec80b6907e92920df74))


### Refactoring

* **core:** move the customer accounts out of [commerce] and call them members ([#253](https://github.com/takumi-mr/AegisCMS/issues/253)) ([713bb25](https://github.com/takumi-mr/AegisCMS/commit/713bb250b5b86605a365d460946d4cd1f20eed8c))
* **core:** move the member accounts into the aegis-members crate ([#254](https://github.com/takumi-mr/AegisCMS/issues/254)) ([cca5640](https://github.com/takumi-mr/AegisCMS/commit/cca56401f89ac4d9cb0d99ed412b0ac29a5e71d1))
* **db:** remove the unused migrations table and duplicate helpers ([#239](https://github.com/takumi-mr/AegisCMS/issues/239)) ([f460abb](https://github.com/takumi-mr/AegisCMS/commit/f460abb31b8f87bb0c22f6a7137b3552e23859f1))
* **db:** stop upgrading old system tables in place ([#241](https://github.com/takumi-mr/AegisCMS/issues/241)) ([7cb730a](https://github.com/takumi-mr/AegisCMS/commit/7cb730a6698e7cc4db917c9339cbdfaa910db672))
* **server:** write custom fields under `fields`, like the responses ([#240](https://github.com/takumi-mr/AegisCMS/issues/240)) ([8a6c333](https://github.com/takumi-mr/AegisCMS/commit/8a6c333c91880da66ba517c8fe2113eb6763b3cf))

## [0.3.0](https://github.com/takumi-mr/AegisCMS/compare/v0.2.0...v0.3.0) (2026-11-04)


### ⚠ BREAKING CHANGES

* **server:** [contact.captcha] and [newsletter.captcha] are removed. Move them to [captcha] and list the targets.

### Features

* **admin:** add initial setup form and auto-detection in LoginView ([#205](https://github.com/takumi-mr/AegisCMS/issues/205)) ([ef54d15](https://github.com/takumi-mr/AegisCMS/commit/ef54d1525f426ee7c15a0a4db856c7938a785bf8))
* **admin:** add missing storybook stories and expand e2e tests ([#198](https://github.com/takumi-mr/AegisCMS/issues/198)) ([5736b7c](https://github.com/takumi-mr/AegisCMS/commit/5736b7c812e6a942e4c3d8f20b2815916667c877))
* **deploy:** publish docker image to ghcr and update deploy scripts ([#201](https://github.com/takumi-mr/AegisCMS/issues/201)) ([8f5626c](https://github.com/takumi-mr/AegisCMS/commit/8f5626c024756015a96931ad2a168f13b1a6626e))
* **plugin:** add a block plugin template and tutorial, and smooth the plugin dev path ([#212](https://github.com/takumi-mr/AegisCMS/issues/212)) ([fee6a39](https://github.com/takumi-mr/AegisCMS/commit/fee6a390cd0071cb074a50d21ce7b652867c03ed))
* **plugin:** improve developer onboarding with scaffolding and lightweight dev server ([#215](https://github.com/takumi-mr/AegisCMS/issues/215)) ([2e0acce](https://github.com/takumi-mr/AegisCMS/commit/2e0acce7a24f3c81b8b5f0603b2ca68c4aa53c0e))
* **runtime:** scale Wasm fuel dynamically by input payload size and log hook failures ([#218](https://github.com/takumi-mr/AegisCMS/issues/218)) ([7695309](https://github.com/takumi-mr/AegisCMS/commit/7695309ef07b6d01ca9a89d68e555b1e5ff82e04))
* **server:** add a review step with a contributor role and a pending status ([#210](https://github.com/takumi-mr/AegisCMS/issues/210)) ([3dc1af6](https://github.com/takumi-mr/AegisCMS/commit/3dc1af6604070b75375ca1a569c828854c459b1b))
* **server:** add aegis init command and initial setup service ([#202](https://github.com/takumi-mr/AegisCMS/issues/202)) ([39532a7](https://github.com/takumi-mr/AegisCMS/commit/39532a7dbc2a5f91d3de9823ba8f734e3702859c))
* **server:** add web installer setup API and standalone setup page ([#204](https://github.com/takumi-mr/AegisCMS/issues/204)) ([c473611](https://github.com/takumi-mr/AegisCMS/commit/c4736116a7f9660fe4a54319dbcb4375c8b010a2))
* **server:** make public identifiers configurable and drop AegisCMS strings ([#200](https://github.com/takumi-mr/AegisCMS/issues/200)) ([4264a54](https://github.com/takumi-mr/AegisCMS/commit/4264a546ef74566e74c74d8ad10f74bb34147a8a))
* **server:** unify CAPTCHA into a shared [captcha] with per-target switches ([#207](https://github.com/takumi-mr/AegisCMS/issues/207)) ([6106aec](https://github.com/takumi-mr/AegisCMS/commit/6106aec420ca05796f442cdb459fe05baf58747a))
* **theme-builder:** improve theme authoring with scaffolding and lightweight dev server ([#216](https://github.com/takumi-mr/AegisCMS/issues/216)) ([1e14506](https://github.com/takumi-mr/AegisCMS/commit/1e145066a787522b2c40ed22a338d7e454926078))


### Bug Fixes

* **server:** reject absolute storage keys to close editor-role file write/delete escape ([#203](https://github.com/takumi-mr/AegisCMS/issues/203)) ([25f2a5b](https://github.com/takumi-mr/AegisCMS/commit/25f2a5b6f40fc2922740311def2223e7575c65b5))


### Performance

* **bench:** remeasure pure database performance excluding audit sync writes ([#214](https://github.com/takumi-mr/AegisCMS/issues/214)) ([dd1079d](https://github.com/takumi-mr/AegisCMS/commit/dd1079db46ab2803465267e13c8f56bf21d992d0))
* **ci:** optimize CI pipeline with caching and selective docker build ([#217](https://github.com/takumi-mr/AegisCMS/issues/217)) ([44c8bd3](https://github.com/takumi-mr/AegisCMS/commit/44c8bd37764503c9097be0a4c3282de0779b325f))
* **runtime:** add append slots and input projection to on-render-page ([#209](https://github.com/takumi-mr/AegisCMS/issues/209)) ([8cf01b0](https://github.com/takumi-mr/AegisCMS/commit/8cf01b074fb95d885dabd4bd3602a64a7517ea7d))
* **runtime:** cache on-render-page results and speed up reading-time ([#213](https://github.com/takumi-mr/AegisCMS/issues/213)) ([67c5218](https://github.com/takumi-mr/AegisCMS/commit/67c5218a342bbd94c172a73478a3ddab4c819730))
* **server:** list published content in SQL so pages do not scale with article count ([#221](https://github.com/takumi-mr/AegisCMS/issues/221)) ([94eaad8](https://github.com/takumi-mr/AegisCMS/commit/94eaad8d78e10b90d67068c1eac0bc9542043c9a))
* switch release profile from Fat LTO to Thin LTO ([#220](https://github.com/takumi-mr/AegisCMS/issues/220)) ([1c68226](https://github.com/takumi-mr/AegisCMS/commit/1c682267372bde14fded5d81b30e81f822fb675d))

## [0.2.0](https://github.com/takumi-mr/AegisCMS/compare/v0.1.0...v0.2.0) (2026-11-02)


### Features

* **core:** apply versioning to the core, SDKs and plugins with release-please ([#194](https://github.com/takumi-mr/AegisCMS/issues/194)) ([a0ef60b](https://github.com/takumi-mr/AegisCMS/commit/a0ef60b26b505dab7b7f8ed77ef224835ea06939))
* **plugin:** add official reading time and post navigation plugins ([#192](https://github.com/takumi-mr/AegisCMS/issues/192)) ([b9f7506](https://github.com/takumi-mr/AegisCMS/commit/b9f7506fc92943bc9daab7dc7a42fe908a5fbb5b))
