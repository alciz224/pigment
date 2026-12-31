<script lang="ts">
  // Deux temps : entrer, puis suivre ses enfants. La session dit lequel.
  import { reprendre, session } from "./lib/session.svelte";
  import { oublierLeCode } from "./lib/code.svelte";
  import { remplacer, suivre, vue } from "./lib/ecrans.svelte";
  import Connexion from "./ecrans/Connexion.svelte";
  import Code from "./ecrans/Code.svelte";
  import Compte from "./ecrans/Compte.svelte";
  import Oubli from "./ecrans/Oubli.svelte";
  import Accueil from "./ecrans/Accueil.svelte";
  import Relier from "./ecrans/Relier.svelte";

  // Le dessin du papier de l'école ouvre « J'ai un code », le nom de connexion déjà écrit. Le
  // nom est après le « # » : il n'est jamais envoyé, et on l'efface aussitôt de l'adresse.
  const nom = /^#nom=([\w.@+-]{1,120})$/.exec(location.hash)?.[1] ?? "";
  if (location.hash) history.replaceState(null, "", location.pathname);
  const connu = reprendre();
  if (!connu && nom) {
    remplacer("connexion");
    history.pushState({ ecran: "code" }, "");
    vue.ecran = "code";
  } else remplacer(connu ? "accueil" : "connexion");
  suivre(() => session.ouverte);

  $effect(() => {
    if (session.ouverte) return;
    oublierLeCode();
    if (vue.ecran === "accueil" || vue.ecran === "relier") remplacer("connexion");
  });
</script>

{#if vue.ecran === "accueil"}<Accueil />
{:else if vue.ecran === "relier"}<Relier />
{:else if vue.ecran === "code"}<Code {nom} />
{:else if vue.ecran === "compte"}<Compte />
{:else if vue.ecran === "oubli"}<Oubli />
{:else}<Connexion />{/if}
