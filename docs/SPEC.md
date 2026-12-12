# oghi — Spécification produit & technique

| | |
|---|---|
| **Version** | 0.9 |
| **Date** | 2026-10-24 |
| **Statut** | Validée fondateur (naming ✓, ladder pricing ✓, scope P0 élargi ✓) |
| **Prochaine étape** | Scaffold du workspace Rust (M0) |
| **Références** | `download/etude-marche-images-og.pdf` (étude de marché, 14 p.) |

---

## 1. Vision & positionnement

**oghi** (Open Graph Hub Images) génère les images de présentation sociale et de README des projets logiciels — statiques **et animées** — à partir de templates HTML + Tailwind v4, alimentées par les données live des registres (GitHub, npm, crates.io, PyPI…).

**La promesse :** configuré une fois, à jour pour toujours, partout.

oghi ne vend pas « des images ». Il vend un **système d'identité visuelle automatique** pour les projets open source et les packages : chaque release, chaque repo, chaque registre, mis à jour sans jamais y penser. L'analogie mentale cible est Vercel (« le déploiement automatique ») appliquée à la couche visuelle.

**Positionnement concurrentiel** (détail dans l'étude de marché) :

- GitHub natif : social preview manuel, sans API, sans customisation → on automatise.
- Socialify : 2,2 k étoiles, MIT, stagné, statique seulement, pas de registres → on le dépasse.
- Satori / next/og / ogimagecn : il faut coder en React et héberger → on est zéro-code, zéro-hébergement, single binaire.
- SaaS génériques (Bannerbear $49, Placid $19, htmlcsstoimage $14+) : pas de connexion registres, pas de spec GitHub → on est 4× moins cher et 10× plus focus.

**Différenciateur n° 1 : le motion design.** Seul moteur du marché produisant nativement des bannières README animées (WebP/GIF via `@keyframes` CSS) depuis des données de registre live. Les images OG sociales restent statiques (les crawlers n'unfurl pas l'animé de façon fiable) ; l'animation vit dans les README GitHub/npm/crates.io/PyPI.

**Flywheel d'acquisition :** les cartes Free portent un watermark discret → elles circulent sur les README et réseaux sociaux → chaque image pointe vers sa page permalink `oghi.dev/{owner}/{repo}` → conversion Free → payant.

## 2. Règle de nommage — ABSOLUE

Le nom du projet est **`oghi`** (avec le h). Le token `ogi` seul est **interdit** dans tout le codebase, la doc, les URLs, les noms de crates et de binaires. Cette règle fait partie de la Definition of Done (§16) et est vérifiée en CI.

| Élément | Valeur officielle |
|---|---|
| Produit | `oghi` |
| Domaine | `oghi.dev` |
| CDN images | `img.oghi.dev` |
| Binaire CLI | `oghi` |
| GitHub Action | `oghi-dev/oghi-action` |
| Org GitHub (à créer) | `oghi-dev` |
| Crates | `oghi-core`, `oghi-registry`, `oghi-render`, `oghi-templates`, `oghi-server`, `oghi-cli`, `oghi-billing` |
| Live URLs | `img.oghi.dev/gh/{owner}/{repo}.png` |
| Permalinks | `oghi.dev/{owner}/{repo}` |

> Note : « oghi » est vérifié libre sur crates.io, npm et GitHub (recherche du 2026-10-24). **Publier les crates v0.0.1 sous notre org dès M0** pour verrouiller les noms.

## 3. Personas

**P1 — Le mainteneur open source** (cœur de cible). Maintient 1 à 10 repos, veut que son projet « ait l'air pro » sans y passer de temps. Douleur : social-preview.png à régénérer à la main à chaque release ; bannières npm/crates inexistantes. Vecteur d'entrée : l'Audit (score) ou une carte vue sur le README d'un autre projet.

**P2 — Le développeur d'application / SaaS**. Veut des OG images dynamiques pour ses pages (blog, changelog, profils). Douleur : monter un pipeline Satori/resvg ou payer un SaaS générique. Vecteur d'entrée : `POST /v1/render` + SDK.

**P3 — L'équipe/org** (monétisation avancée). Plusieurs seats, veut une charte cohérente partout, facture centrale. Vecteur d'entrée : Brand Kit partagé.

## 4. Périmètre de lancement

Le fondateur a demandé **le maximum de features en P0**. Le périmètre jour 1 est donc volontairement ambitieux ; les jalons M0→M7 (§15) le séquencent pour livrer de la valeur testable à chaque étape.

### 4.1 Scope P0 (lancement)

| # | Feature | Détail |
|---|---|---|
| P0-1 | Moteur de rendu Takumi v2 | Crate `takumi` embarquée ; rendu PNG/JPEG/WebP/SVG ; layout flexbox + grid ; Tailwind v4 via attribut `tw` ; text layout porté de Chromium |
| P0-2 | Format template HTML + MiniJinja | HTML + `<style>` CSS + `tw`, données injectées MiniJinja ; hot-reload local |
| P0-3 | **12 templates statiques** launch (§6.4), chacun avec variantes dark/light/auto |
| P0-4 | **Animations** : 6 presets `@keyframes` (§11) → export **WebP animé / GIF / APNG** + poster PNG |
| P0-5 | Thèmes dark / light / **auto** (README GitHub via `<picture>` + `prefers-color-scheme`) |
| P0-6 | Watermark serveur (tier Free), injecté dans l'arbre de rendu |
| P0-7 | Adaptateur GitHub complet : repo card, user card, org card (stars, forks, issues, lang, contributors, latest release) |
| P0-8 | Adaptateurs registres : **npm, crates.io, PyPI** (APIs JSON publiques) |
| P0-9 | Cache ETag/304 (les 304 ne consomment pas le quota), single-flight, stale-while-revalidate + mention « cached » en cas d'API down |
| P0-10 | **Webhook GitHub** release/push → purge cache + re-render automatique (« smart refresh ») |
| P0-11 | Live URLs `img.oghi.dev` derrière CDN |
| P0-12 | **oghi CLI** : `init`, `render`, `watch`, `doctor`, `release` (§6.6) |
| P0-13 | **GitHub Action** `oghi-sync` : commit `social-preview.png` + bannière README |
| P0-14 | API REST publique + clés API (+ quota) |
| P0-15 | **oghi Audit** : scan présence sociale d'un repo, score /100, fixes 1 clic (§9) |
| P0-16 | **Brand Kit** : couleurs, fonts Google, logo upload — appliqué à tous les templates |
| P0-17 | **Release Kit** : `oghi release vX.Y.Z` → carte OG + bannière README + tailles X/LinkedIn/Reddit (§10) |
| P0-18 | Pages permalink `oghi.dev/{owner}/{repo}` : carte + formats + snippets Markdown/HTML copy-paste |
| P0-19 | Playground web : formulaire + preview live, partage d'URL de config |
| P0-20 | Dashboard minimal : historique de rendus, clés API, usage, Brand Kit |
| P0-21 | Auth GitHub OAuth + **billing Lemon Squeezy** (checkout + webhooks) |
| P0-22 | Fonts packagées : Geist (built-in Takumi), Inter, JetBrains Mono, Noto Sans + variantes |

### 4.2 Scope P1 (trimestre 1 post-lancement)

| # | Feature | Détail |
|---|---|---|
| P1-1 | Registres additionnels : Docker Hub, Hugging Face, Homebrew |
| P1-2 | Repos privés (OAuth scope `repo`, revue sécurité dédiée) |
| P1-3 | Gallery communautaire de templates (fork, submit, modération) |
| P1-4 | Analytics de vues des cartes (logs CDN) — inclus dans Pro |
| P1-5 | Team/org : seats, templates org partagés, SSO GitHub org, facture centrale (tier Team) |
| P1-6 | SDK TypeScript |
| P1-7 | `measure()` exposé dans le CLI et l'API |
| P1-8 | Profile README Kit (header animé + stats + badges cohérents) |
| P1-9 | Upload de fonts custom (Pro) |
| P1-10 | Réglages d'animation avancés (durée, easing, délai par élément) |

### 4.3 Scope P2 (plus tard) & non-goals v1

**P2 :** PDF paginé via `takumi-pdf` (release notes, rapports), vidéo MP4, marketplace payante de templates, unfurl Slack/Discord, intégrations mdBook/VitePress/Docusaurus.

**Non-goals v1 (tranchés) :** éditeur drag-and-drop ; éditeur de timeline ; rendu dans un headless browser ; support des plateformes hors registres listés ; SMIL/SVG animé (fragile sur GitHub/crates.io — l'animé passe par WebP/GIF/APNG raster).

## 5. Architecture

### 5.1 Cargo workspace

```text
oghi/
├── Cargo.toml            # workspace
├── crates/
│   ├── oghi-core/         # erreurs, config, types métier partagés, usage/quota
│   ├── oghi-registry/     # trait Source + adaptateurs GitHub/npm/crates/PyPI
│   ├── oghi-render/       # Takumi + MiniJinja + watermark + pipeline animation
│   ├── oghi-templates/    # les 12 templates (assets embarqués) + schéma de config
│   ├── oghi-server/       # axum : API, live URLs, webhooks, auth, billing glue
│   ├── oghi-cli/          # binaire `oghi` (init/render/watch/doctor/release)
│   └── oghi-billing/      # tiers, quotas, client Lemon Squeezy
├── web/                  # dashboard + playground + permalinks (Next.js, consomme l'API)
├── action/               # repo de la GitHub Action oghi-sync
├── docs/                 # SPEC.md, ADRs, guide d'écriture de templates
└── golden/               # rendus de référence (tests de non-régression pixel)
```

> Convention : préfixe obligatoire `oghi-` pour toutes les crates et répertoires (noms de crates valides : minuscules + tirets).

### 5.2 Stack

| Couche | Choix | Justification |
|---|---|---|
| Langage | Rust (edition 2024, stable) | single binaire, perf, le positionnement produit |
| Rendu | `takumi` v2 (MIT/Apache-2.0, 3,1 k ⭐, utilisé par Nuxt OG Image) | animé natif, Tailwind v4, grid, sans browser |
| Templating | `minijinja` | synthaxe Jinja connue de tous les front-devs |
| Serveur | `axum` + `tokio` | standard, tower middleware |
| DB | PostgreSQL + `sqlx` (migrations versionnées) | usage, clés, abonnements |
| Cache | Redis (single-flight + compteurs) + CDN Cloudflare (ETag) | coût marginal ≈ 0 en Free |
| Web | Next.js + Tailwind + shadcn/ui | cohérence avec l'écosystème ogimagecn |
| Billing | Lemon Squeezy (Merchant of Record) | gère TVA/facturation, paiement GitHub-friendly |
| Déploiement | Fly.io / Hetzner + Cloudflare | egress maîtrisé |
| Observabilité | `tracing` + Grafana Cloud (gratuit) | |

### 5.3 Flux de rendu (chemin chaud)

```text
GET img.oghi.dev/gh/{owner}/{repo}.webp?template=repo-gradient&theme=auto&animation=entrance-rise
  → CDN (Cloudflare) ─ hit cache → 304/PNG ✅ (0 CPU)
  → oghi-server
      ├─ auth tier (watermark ? quota ?)            [oghi-billing]
      ├─ résolution source : ETag GitHub → 304 ?    [oghi-registry]
      │    ├─ 304 + cache chaud → données cachées (0 quota consommé)
      │    └─ 200 → fetch JSON → normalisation en `ProjectData`
      ├─ single-flight Redis (clé = hash requête) — dédoublonnage burst
      ├─ Brand Kit + watermark → contexte template  [oghi-billing/oghi-core]
      ├─ MiniJinja → HTML → Takumi                  [oghi-render]
      │    ├─ statique : render() → PNG/JPEG/WebP/SVG
      │    └─ animé   : renderAnimation() → WebP/APNG/GIF (+ poster PNG)
      └─ réponse + Cache-Control + ETag image
```

Coût marginal d'une carte Free rendue une fois puis servie par CDN : ≈ 5 ms CPU + egress CDN. C'est ce qui rend le tier Free illimité soutenable.

## 6. Spécifications détaillées par crate

### 6.1 `oghi-core`

Types métier partagés et logique transverse : `ProjectData` (modèle normalisé multi-registres, cf. §6.2), `RenderSpec` (template, thème, format, dimensions, animation, palette overrides), erreurs unifiées (`thiserror`), config (deserialisée d'env + `oghi.toml` pour le CLI), gestion des quotas et compteurs d'usage. Aucune dépendance réseau ici : cette crate doit rester testable hors ligne.

### 6.2 `oghi-registry`

Un trait unique, toutes les sources :

```rust
#[async_trait]
pub trait Source {
    fn kind(&self) -> SourceKind;                 // GitHub | Npm | Crates | PyPI | …
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> Result<Fetched, SourceError>;
    fn normalize(&self, payload: &Json) -> Result<ProjectData>;
}
```

- `Fetched::NotModified` en cas de 304 → **ne consomme pas le quota** (règle produit forte, affichée dans la doc et le dashboard).
- `ProjectData` normalisé : nom, description, version, stars/téléchargements, langage, license, contributors (top N), dernier release (tag, date, notes), URLs (repo, homepage), registry meta (registre spécifique : downloads npm, crates downloads…).
- Rate limits GitHub : auth app/installation token en serveur + cache ETag agressif ; fallback dégradé gracieux (données stale + bandeau « cached » rendu dans la carte).
- P0 : GitHub, npm (registry.npmjs.org), crates.io (crates.io/api), PyPI (pypi.org/pypi). P1 : Docker Hub, Hugging Face, Homebrew.

### 6.3 `oghi-render`

- Entrée : `RenderSpec` + `ProjectData` + `BrandKit` (+ watermark flag).
- Pipeline : MiniJinja rend le HTML du template (avec `<style>` et `tw`) → Takumi parse → layout → raster.
- Statique : PNG (défaut), JPEG, WebP, SVG. Animé : WebP animé (défaut), GIF, APNG + poster PNG (1ʳᵉ frame) systématiquement produit.
- **Watermark** : injecté comme élément de l'arbre de rendu (badge coin inférieur droit, texte **« oghi.dev »**, opacité 0.85, contraste auto sur la palette) — jamais en post-traitement bitmap, pour rester net en WebP/GIF.
- Fonts : registry de fonts embarquées (Geist, Inter, JetBrains Mono, Noto Sans) chargées dans Takumi au boot ; Takumi ne lit jamais les fonts système (contrainte moteur, cf. docs Takumi).
- `measure()` interne pour le mode debug CLI (`oghi doctor --measure`).
- Golden tests : chaque template × thème × format a un rendu de référence dans `golden/` (hash pixel). Toute PR qui modifie le rendu doit justifier le diff.

### 6.4 `oghi-templates` — format et catalogue launch

**Format d'un template** (dossier auto-contenu, embarqué via `include_dir`) :

```text
templates/repo-gradient/
├── template.html      # HTML + MiniJinja ; <style> inline ; classes Tailwind v4 via tw=""
├── oghi.toml          # meta : nom, description, slots (quelles données sont affichées),
│                      #   presets de dimensions, options (animation supportée ? fonts requises)
└── preview.png        # aperçu pour la galerie
```

Variables MiniJinja exposées : `project` (ProjectData), `brand` (BrandKit), `theme` (dark|light), `meta` (dimensions, watermark). Les 12 templates P0 :

| Template | Contenu | Animable |
|---|---|---|
| `repo-classic` | avatar + nom + description + stats (stars/forks/issues) + lang | entrance-rise |
| `repo-gradient` | fond gradient (palette brand), stats en count-up | entrance-rise, count-up, gradient-spin |
| `repo-terminal` | style shell : `$ gh repo view` + output colorisé, curseur clignotant | terminal-type |
| `repo-minimal` | typographie seule, grande marge, monochrome | shimmer |
| `repo-contributors` | grille d'avatars contributeurs + total | carousel |
| `release-notes` | tag + date + top 3 changelog entries | entrance-rise |
| `blog-post` | titre + auteur + date + hero | shimmer |
| `changelog` | liste versions récentes | shimmer |
| `quote` | citation/testimonial + attribution | shimmer |
| `package-card` | carte npm/crates/PyPI : version, downloads, license | count-up |
| `profile-banner` | bannière README large (1280×320) pour profil GitHub | entrance-rise |
| `org-card` | org : repos count, membres, focus | carousel |

Chaque template décline dark/light et supporte les dimensions presets : `og` (1200×630), `x` (1600×900), `linkedin` (1200×627), `readme` (1280×320), `square` (1080×1080).

**Guide d'auteur** (docs/templates.md) : écrire un template = HTML/CSS + les variables ci-dessus, tester avec `oghi watch`, soumettre en PR. Objectif DX : « n'importe quel front-dev en 20 minutes ». Les blocks ogimagecn (MIT) servent de référence design pour enrichir le catalogue en P1.

### 6.5 `oghi-server` — API

Base : `https://api.oghi.dev` (v1). Auth : `Authorization: Bearer <api_key>` ou session OAuth (dashboard).

| Méthode & route | Description | Auth |
|---|---|---|
| `GET /gh/:owner/:repo.(png|jpg|webp|svg|gif)` | carte GitHub live (query : `template`, `theme`, `animation`, palette overrides) | publique (watermark si Free) |
| `GET /npm/:pkg.(…)`, `/crates/:name.(…)`, `/pypi/:pkg.(…)` | cartes registres live | idem |
| `GET /:owner/:repo` | **page permalink** (web) : carte + tous formats + snippets copy-paste | publique |
| `POST /v1/render` | rendu arbitraire (template + data inline ou source ref) → binaire | clé API |
| `POST /v1/render/preview` | rendu sandbox playground (session, non compté quota, rate-limit IP) | session |
| `GET /v1/templates` / `GET /v1/templates/:id` | catalogue + meta (slots, dimensions, options) | publique |
| `GET /v1/audit/:owner/:repo` | rapport Audit complet (§9) | session ou clé |
| `POST /v1/releases` | Release Kit (§10) → bundle de rendus + snippets | clé API |
| `POST /v1/webhooks/github` | récepteur release/push → purge cache + re-render | signature HMAC |
| `POST /v1/webhooks/lemonsqueezy` | événements billing (ordre, upgrade, churn) | signature |
| `GET /v1/me`, `GET /v1/usage` | profil tier, compteurs quota (fenêtre courante) | session/clé |
| `GET/POST/DELETE /v1/keys` | gestion clés API (max 3 par user) | session |
| `GET/PUT /v1/brand-kit` | Brand Kit (couleurs, font, logo) | session |
| `GET /auth/github`, `/auth/github/callback` | OAuth flow | — |

Contraintes : réponses images en `Cache-Control: public, max-age=300, stale-while-revalidate=86400` + ETag ; erreurs JSON canoniques (`code`, `message`, `hint`) ; idempotence sur `POST /v1/render` via `Idempotency-Key`.

### 6.6 `oghi-cli` — binaire `oghi`

| Commande | Comportement |
|---|---|
| `oghi init` | wizard interactif : choix template, thème, registre → écrit `oghi.toml` + snippets README |
| `oghi render [chemin\|url]` | rendu local (offline : données statiques du `oghi.toml`) ou distante → fichiers |
| `oghi watch` | serveur local + hot-reload : édition template → re-render instantané dans le navigateur |
| `oghi doctor` | vérifie OG tags d'un site/repo, fonts, dimensions presets, validité `oghi.toml` — sous-ensemble local de l'Audit |
| `oghi release vX.Y.Z [--announce]` | **Release Kit** : génère le bundle complet (§10) ; `--announce` prépare le texte de post |
| `oghi templates [list\|new]` | liste/scaffold un template custom |
| `oghi login` / `oghi whoami` | OAuth device flow |

DX non négociable : binaire unique statique, < 20 Mo, cold start < 100 ms, `--json` partout, messages d'erreur avec `hint`.

### 6.7 `oghi-web` (dashboard + playground + permalinks)

Trois surfaces publiques : **permalinks** (`oghi.dev/{owner}/{repo}`, SSR, SEO — c'est la landing de chaque carte), **playground** (formulaire live → `/v1/render/preview`, URL de config partageable), **landing** (positionnement + galerie). Dashboard authentifié : historique de rendus, clés API, usage (jauge quota + rappel « les 304 ne comptent pas »), Brand Kit, checkout Lemon Squeezy.

### 6.8 `oghi-billing`

Tiers et quotas validés :

| | **Free** $0 | **Maker** $7/mois | **Pro** $15/mois | **Team** $39/mois | **Enterprise** self-host |
|---|---|---|---|---|---|
| Watermark | ✅ discret | — | — | — | — |
| Rendus dynamiques/mois | 30 (dashboard) | 1 000 | 10 000 fair-use | 50 000 pool | illimité |
| Live URLs via CDN | illimitées (cache public) | illimitées | illimitées | illimitées | illimitées |
| Requêtes 304 | ne comptent pas | ne comptent pas | ne comptent pas | ne comptent pas | — |
| Templates statiques | 10/12 | 12/12 | 12/12 | 12/12 | 12/12 |
| Animations | 2 presets teaser | 3 presets | **6 presets + export WebP/GIF/APNG** | 6 presets | 6 presets |
| Brand Kit | — | couleurs + Google Fonts | **+ logo upload + fonts custom** (P1.9) | partagé org | — |
| CLI + GitHub Action | — | ✅ | ✅ | ✅ | ✅ |
| Repos privés | — | — | ✅ (P1.2) | ✅ | — |
| Release Kit | — | manuel | **auto (webhook release)** | auto | auto |
| Audit | 3 scans/mois | 30/mois | illimité | illimité | illimité |
| Analytics cartes | — | — | ✅ (à partir P1.4) | ✅ | — |
| Seats | 1 | 1 | 1 | 5 | ∞ |

Implémentation : Lemon Squeezy (checkout hosted, webhooks signés, portal client) ; plans mappés par variant IDs ; feature flags par tier résolus à chaque requête (cache Redis 60 s) ; annual = 2 mois off ; granular quota : compteurs Redis fenêtre glissante, réponse `429` avec `X-RateLimit-*` et hint d'upgrade.

## 7. Modèle de données (PostgreSQL)

```sql
users            (id uuid pk, github_id bigint uniq, login, email, avatar_url,
                  tier enum('free','maker','pro','enterprise'),
                  lemon_customer_id, created_at, updated_at)
api_keys         (id uuid pk, user_id fk, name, key_hash, prefix, last_used_at,
                  revoked_at, created_at)                    -- max 3 actifs / user
brand_kits       (id uuid pk, user_id fk uniq, colors jsonb, font varchar,
                  logo_url, footer_text, corner_style, updated_at)
renders          (id uuid pk, user_id fk null, source_kind, source_id, template_id,
                  theme, format, animated bool, width, height,
                  duration_ms int, cache_hit bool, created_at)   -- historique 90 j
usage_counters   (user_id fk, window_start date, dynamic_renders int,
                  audit_scans int, pk (user_id, window_start))
subscriptions    (id uuid pk, user_id fk, lemon_subscription_id, variant_id,
                  status, current_period_end, created_at)
audit_reports    (id uuid pk, owner, repo, uniq(owner,repo), score int,
                  findings jsonb, scanned_at)
```

Compteurs temps réel + single-flight : Redis (clés `usage:{user}:{yyyymm}`, `flight:{hash}`, `etag:{source}` TTL 24 h). Endpoints webhook : secrets en config, pas en DB (v1).

## 8. Schéma d'URLs & formats de sortie

```text
img.oghi.dev/gh/{owner}/{repo}.{ext}          ext ∈ png|jpg|webp|svg|gif
img.oghi.dev/npm/{pkg}.{ext}
img.oghi.dev/crates/{name}.{ext}
img.oghi.dev/pypi/{pkg}.{ext}

Query params : template, theme (dark|light|auto), animation, palette (hash),
               w, h (dans les presets), watermark (ignoré si tier Free)
```

Règles formats : OG social = PNG statique 1200×630 (défaut) ; README = WebP animé si `animation` présent, sinon PNG ; GIF = fallback compat maximale (256 couleurs — le poster PNG accompagne toujours l'animé). `theme=auto` sert les deux variantes et l'utilisateur les branche via `<picture>` (snippet fourni sur la page permalink).

Snippet README type (généré par `oghi init`, la page permalink et l'Action) :

```html
<picture>
  <source media="(prefers-color-scheme: dark)"
          srcset="https://img.oghi.dev/gh/{owner}/{repo}.webp?template=repo-gradient&theme=dark&animation=entrance-rise">
  <img src="https://img.oghi.dev/gh/{owner}/{repo}.webp?template=repo-gradient&theme=light" alt="{repo}">
</picture>
```

## 9. Spécification oghi Audit — le hook d'acquisition

L'Audit scanne la « présence sociale » d'un repo et produit un **score /100** + des fixes actionnables. C'est le point d'entrée gratuit (SEO + partage « ton repo a 42/100 ») et la passerelle vers les autres features.

| Check | Points | Fix 1 clic |
|---|---|---|
| Description du repo | 10 | suggestion éditée via API (si scope) |
| Topics (≥ 3) | 10 | suggestions depuis le langage/écosystème |
| `social-preview.png` présent & dimensions OG | 15 | générer + committer (Action) |
| OG tags du site/homepage (og:image, og:title) | 15 | template blog + snippet |
| Bannière README (image d'entête) | 15 | carte oghi + snippet `<picture>` |
| Template visuel cohérent (Brand Kit détecté) | 10 | appliquer Brand Kit |
| Registres secondaires couverts (npm/crates/PyPI card) | 15 | générer les cartes |
| Release récente < 90 j | 10 | — (info) |

Sortie : rapport JSON (`/v1/audit/...`) + page rendue partageable. Quota par tier (§6.8). Le scan réutilise `oghi-registry` — zéro nouveau fetcher.

## 10. Spécification Release Kit

Déclencheurs : CLI (`oghi release vX.Y.Z`), API (`POST /v1/releases`), auto (webhook GitHub `release.published` pour Pro+).

Bundle généré en une fois :

1. Carte OG 1200×630 (template `release-notes`) — PNG
2. Bannière README 1280×320 animée (WebP) + poster PNG + GIF fallback
3. Formats sociaux : X 1600×900, LinkedIn 1200×627, Reddit/square 1080×1080
4. Snippets : HTML/Markdown README, meta tags HTML, texte de post (option `--announce` : template de post X/LinkedIn avec tag + changelog)
5. Option Action : commit du bundle dans `/.oghi/` (branche courante) + PR automatique

## 11. Bibliothèque d'animations (6 presets P0)

Implémentation : `@keyframes` CSS dans le `<style>` du template, exécutées par `renderAnimation()` de Takumi. Paramètres fixes v1 (durée/loop) — réglages fins en P1.10.

| Preset | Effet | Durée | Loop |
|---|---|---|---|
| `entrance-rise` | titre + stats : fade + slide-up séquencés | 1,2 s | non (gel sur frame finale) |
| `count-up` | chiffres qui défilent 0 → valeur réelle | 1,5 s | non |
| `shimmer` | balayage lumineux sur badge/titre | 2 s | oui |
| `gradient-spin` | rotation lente du gradient de fond | 6 s | oui |
| `carousel` | avatars contributeurs défilant | 4 s | oui |
| `terminal-type` | frappe ligne à ligne + curseur clignotant | 2 s | non, curseur en boucle |

Contraintes : budget poids — WebP animé ≤ 300 Ko (README-friendly), GIF fallback généré en 12 fps si demandé ; `prefers-reduced-motion` hors périmètre (contexte `<img>` README, pas de média query fiable).

Diffusion vidéo (v3.1) : les conversions MP4/WebM partent de la rendue **APNG maîtresse** (plein tarif d'images, sans quantification de palette) et répètent la timeline source (`-stream_loop` ffmpeg) jusqu'au plancher de 3 s — une entrée de 1,2 s se livre en vidéo de 3,6 s à 25 fps (90 images), le GIF restant encodé à 12 fps pour son budget propre.

## 12. Métriques de succès (90 jours post-lancement)

| Métrique | Cible J+90 |
|---|---|
| Repos actifs avec live URL oghi (≥ 1 fetch/sem.) | 500 |
| Impressions watermark (fetch CDN cartes Free) | 250 k/mois |
| Conversion Free → payant | 2–5 % |
| MRR | 750 $ |
| Scans Audit / semaine | 1 000 |
| Templates communautaires soumis (pré-galerie, via PR) | 10 |

North star : **nombre de README vivants** portant une carte oghi à jour.

## 13. Jalons

| Jalon | Contenu | Sortie testable |
|---|---|---|
| **M0** (~sem. 0–1) | Scaffold workspace, CI (fmt/clippy/test + **check nommage §16**), spike Takumi end-to-end : template statique + `@keyframes` → WebP, golden tests en place, **réservation crates `oghi-*` + domaine** | `cargo run` rend une carte + un WebP animé |
| **M1** (sem. 1–2) | `oghi-core` types, `oghi-render` pipeline complet (MiniJinja→Takumi, watermark, formats), 4 templates (`repo-classic`, `repo-gradient`, `repo-terminal`, `repo-minimal`) | CLI `oghi render` + `oghi watch` |
| **M2** (sem. 2–3) | `oghi-registry` : GitHub + ETag/single-flight ; 4 templates registres (`release-notes`, `package-card`, `repo-contributors`, `profile-banner`) | live URL locale + carte à jour |
| **M3** (sem. 3–4) | Animations 6 presets + export WebP/GIF/APNG + posters ; 4 templates restants | carte animée complète |
| **M4** (sem. 4–5) | `oghi-server` (axum) : live URLs publiques, `/v1/render`, clés API, quotas Redis, OAuth, **billing Lemon Squeezy ON** | API en prod, paiement possible |
| **M5** (sem. 5–6) | `oghi-web` : permalinks SEO + playground + landing ; Audit (score + rapport) | produit public démo-able |
| **M6** (sem. 6–7) | GitHub Action `oghi-sync`, webhooks (GitHub + purge), Release Kit CLI + auto, `oghi doctor`, adaptateurs npm/crates/PyPI finalisés | **bêta publique** |
| **M7** (sem. 7–8) | Dashboard (historique, usage, Brand Kit), durcissement (rate limits, abuse), docs, launch (Show HN, r/rust, X) | **lancement** |

## 14. Risques & mitigations

| Risque | Impact | Mitigation |
|---|---|---|
| API Takumi v2 jeune, churn rapide | rendus cassés à l'upgrade | version pinned + golden tests pixel + upgrade trimestriel planifié avec diff visuel |
| Rate limits GitHub en growth | cartes stale | GitHub App + installation tokens, ETag agressif, stale-while-revalidate, fallback cache |
| Abus du tier Free (hotlinking massif) | coûts CDN/CPU | cache CDN public (coût marginal ≈ 0), rate limit IP, quota burst, Cloudflare Bot Fight |
| Squatting des noms `oghi-*` | marque | publier les crates stub dès M0 (§2) |
| Lemon Squeezy (MoR) : KYC/délais payouts | monétisation retardée | compte créé dès M0, test checkout en M4, plan B Paddle |
| Différenciation copiable (Takumi est public) | compression | la défense n'est pas le moteur mais **la couche registres + distribution + Brand Kit + galerie** (cf. étude de marché : le rendu est commoditisé, la valeur est dans les données et la distribution) |
| Pas d'API GitHub pour l'upload social-preview | friction Action | l'Action commite le fichier dans le repo (approche documentée), fix 1 clic via PR |

## 15. Questions ouvertes

1. Org GitHub : `oghi-dev` (recommandé) vs `oghi` si dispo — à créer dès M0.
2. Marque : déposer `oghi` (EUIPO, ~850 €) avant le lancement public ?
3. Egress : budget Cloudflare gratuit vs payant — seuil de bascule à instrumenter dès M4.
4. Designs portés d'ogimagecn (MIT) : notice d'attribution `THIRD_PARTY_NOTICES.md` à rédiger.
5. Fonts Google packagées : vérifier les licences OFL par famille et les lister au même fichier.
6. `oghi.toml` : versionner le schéma (`schema_version`) dès M1 pour anticiper la galerie P1.

## 16. Definition of Done (par PR)

1. `cargo fmt --check`, `cargo clippy -- -D warnings`, tests unitaires + golden passent.
2. **Check nommage CI** : aucun token `ogi` isolé (regex `\bugi\b` hors `oghi`) dans le diff — le job échoue sinon (script `scripts/check-naming.sh`).
3. Toute route API nouvelle : test d'intégration + erreurs canoniques + doc OpenAPI.
4. Tout template nouveau : golden renders (dark/light × og/readme) + `preview.png`.
5. Toute feature quottée : compteurs branchés + tests 429.
6. Perf : chemin chaud P95 < 50 ms (cache chaud) et < 250 ms (rendu complet), mesuré en CI sur le repo de référence.


