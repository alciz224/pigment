<script lang="ts">
  // Deux temps : entrer, puis suivre ses enfants. La session dit lequel.
  import { reprendre, session } from "./lib/session.svelte";
  import { oublierLeCode } from "./lib/code.svelte";
  import { oublierLesLectures } from "./lib/lecture.svelte";
  import { oublierLesBrouillons } from "./lib/brouillon.svelte";
  import { aller, estDedans, oublierLesEcrans, remplacer, suivre, vue } from "./lib/ecrans.svelte";
  import Connexion from "./ecrans/Connexion.svelte";
  import Code from "./ecrans/Code.svelte";
  import Compte from "./ecrans/Compte.svelte";
  import Oubli from "./ecrans/Oubli.svelte";
  import Accueil from "./ecrans/Accueil.svelte";
  import Relier from "./ecrans/Relier.svelte";
  import Dossier from "./ecrans/Dossier.svelte";
  import Page from "./ecrans/Page.svelte";
  import Ecrire from "./ecrans/Ecrire.svelte";

  // Le dessin du papier de l'école ouvre « J'ai un code », le nom de connexion déjà écrit. Le
  // nom est après le « # » : il n'est jamais envoyé, et on l'efface aussitôt de l'adresse. Même
  // déjà connecté : qui scanne un papier veut s'en servir (nouveau code après un oubli).
  const nom = /^#nom=([\w.@+-]{1,120})$/.exec(location.hash)?.[1] ?? "";
  if (location.hash) history.replaceState(history.state, "", location.pathname);
  remplacer(reprendre() ? "accueil" : "connexion");
  if (nom) aller("code");
  suivre(() => session.ouverte);

  $effect(() => {
    if (session.ouverte) return;
    oublierLeCode();
    oublierLesLectures();
    oublierLesBrouillons();
    oublierLesEcrans();
    if (estDedans()) remplacer("connexion");
  });
  const ou = $derived(vue.ou);
</script>

{#key vue.n}
  {#if ou.ecran === "accueil"}<Accueil />
  {:else if ou.ecran === "dossier"}<Dossier inscription={ou.inscription ?? ""} />
  {:else if ou.ecran === "page"}<Page inscription={ou.inscription ?? ""} page={ou.page ?? ""} choix={ou.choix ?? ""} />
  {:else if ou.ecran === "ecrire"}<Ecrire inscription={ou.inscription ?? ""} objet={ou.page ?? ""} cible={ou.choix ?? ""} />
  {:else if ou.ecran === "relier"}<Relier />
  {:else if ou.ecran === "code"}<Code {nom} />
  {:else if ou.ecran === "compte"}<Compte />
  {:else if ou.ecran === "oubli"}<Oubli />
  {:else}<Connexion />{/if}
{/key}
