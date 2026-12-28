<script lang="ts">
  // Une seule fois par poste : où est le serveur de l'école, et le code donné par la direction
  // (D-097), échangé aussitôt contre la clé du poste.
  import { onMount } from "svelte";
  import { moteur, phrase } from "../lib/moteur";
  import Formulaire from "../composants/Formulaire.svelte";
  import Champ from "../composants/Champ.svelte";
  import Refus from "../composants/Refus.svelte";
  import School from "@lucide/svelte/icons/school";
  import Server from "@lucide/svelte/icons/server";
  import KeyRound from "@lucide/svelte/icons/key-round";

  let { fait }: { fait: () => void } = $props();
  let dejaRelie = $state(false);
  let adresse = $state("");
  let code = $state("");
  let refus = $state("");
  let envoi = $state(false);

  // Déjà relié : l'adresse connue est reprise, et l'on peut revenir.
  onMount(async () => {
    const p = await moteur.poste().catch(() => null);
    if (p && !adresse) adresse = p.adresse;
    dejaRelie = p !== null;
  });

  async function relier(e: SubmitEvent) {
    e.preventDefault();
    refus = "";
    envoi = true;
    try {
      await moteur.configurerPoste(adresse, code);
      fait();
    } catch (err) {
      refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

<Formulaire
  icone={School}
  titre="Relier ce poste à l'école"
  aide="Une seule fois. L'adresse et le code se lisent à l'écran « Postes et téléphones »."
  onsubmit={relier}
>
  <Champ
    etiquette="Adresse du serveur de l'école"
    icone={Server}
    bind:value={adresse}
    placeholder="192.168.1.10:8080"
    autocomplete="off"
    aide="Le serveur de l'école, sur le réseau de l'école."
  />
  <Champ
    etiquette="Code du poste"
    icone={KeyRound}
    bind:value={code}
    placeholder="ABCD EFGH"
    autocomplete="off"
    spellcheck="false"
    aide="Donné par la direction, il sert une seule fois. La longue clé de l'installation convient aussi."
  />
  {#if refus}<Refus message={refus} />{/if}
  <button type="submit" class="principal" disabled={envoi}>
    {envoi ? "Un instant…" : "Relier le poste"}
  </button>
  {#if dejaRelie}<button type="button" class="lien" onclick={fait}>Revenir à la connexion</button>{/if}
</Formulaire>
