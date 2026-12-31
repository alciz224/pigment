<script lang="ts">
  // Le code du premier directeur, montré une fois (D84, D-117) : à noter avant de continuer.
  import type { RemiseDirecteur } from "../lib/types";
  import Formulaire from "./Formulaire.svelte";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Check from "@lucide/svelte/icons/check";

  let { titre, remise, fait }: { titre: string; remise: RemiseDirecteur; fait: () => void } = $props();
</script>

<Formulaire
  icone={KeyRound}
  {titre}
  aide="Un code à remettre à {remise.nom_affiche}."
  onsubmit={(e) => {
    e.preventDefault();
    fait();
  }}
>
  <div class="creer-code">
    <output class="personnel-code">{remise.code}</output>
    <span>Se connecte avec : <strong>{remise.identifiant}</strong></span>
  </div>
  <p class="doux">{remise.phrase}</p>
  <button type="submit" class="principal"><Check size={18} /> C'est noté</button>
</Formulaire>
