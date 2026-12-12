/** oghi platform SPA — entrypoint.
 *
 * Boot order matters: the session is resolved BEFORE the first render so
 * the `#/app` guard can act synchronously (no auth flicker), then the hash
 * router takes over every `#/…` location. */

import "./styles/app.css";

import { initAnalytics } from "./lib/analytics";
import { Router } from "./lib/router";
import { refreshSession } from "./lib/session";

import { home } from "./views/home";
import { templates } from "./views/templates";
import { templateDetail } from "./views/template-detail";
import { pricing } from "./views/pricing";
import { docs } from "./views/docs";
import { login } from "./views/login";
import { notFound } from "./views/notfound";

import { requireSession } from "./views/app/shell";
import { dashboard } from "./views/app/dashboard";
import { studio } from "./views/app/studio";
import { renders } from "./views/app/renders";
import { keys } from "./views/app/keys";
import { brand } from "./views/app/brand";
import { billing } from "./views/app/billing";
import { settings } from "./views/app/settings";

const router = new Router();

// Public surfaces.
router.add("/", home);
router.add("/templates", templates);
// Public playground — no login wall: anyone configures + renders live.
router.add("/templates/:id", templateDetail);
router.add("/pricing", pricing);
router.add("/docs", docs);
router.add("/login", login);

// App surfaces (session-guarded; the guard echoes the return path).
router.add("/app", dashboard, () => requireSession("/app"));
router.add("/app/studio", studio, () => requireSession("/app/studio"));
router.add("/app/renders", renders, () => requireSession("/app/renders"));
router.add("/app/keys", keys, () => requireSession("/app/keys"));
router.add("/app/brand", brand, () => requireSession("/app/brand"));
router.add("/app/billing", billing, () => requireSession("/app/billing"));
router.add("/app/settings", settings, () => requireSession("/app/settings"));

router.fallback(notFound);

// Product analytics (self-hosted Umami via `/v1/bootstrap`) — first-party,
// cookieless and a silent no-op when the deployment has it disabled.
initAnalytics();

void (async () => {
  await refreshSession();
  await router.start();
})();
