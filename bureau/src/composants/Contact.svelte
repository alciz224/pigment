<script module lang="ts">
  export interface ContactSaisi {
    lien: string;
    nom: string;
    prenom: string;
    telephone: string;
  }
  export const contactVide = (): ContactSaisi => ({ lien: "mere", nom: "", prenom: "", telephone: "" });
  /** Ce que le moteur attend ; rien si rien n'est écrit. Un téléphone seul part aussi : le moteur dit ce qui manque. */
  export const tuteurDe = (c: ContactSaisi) =>
    c.nom.trim() || c.prenom.trim() || c.telephone.trim()
      ? { nom: c.nom, prenom: c.prenom, telephone: c.telephone.trim() || null, lien: c.lien }
      : null;
</script>

<script lang="ts">
  // La personne à appeler pour un élève (D-110) : son lien, son nom, son téléphone. Le moteur la
  // retrouve si elle est déjà connue de l'école.
  import Heart from "@lucide/svelte/icons/heart";
  import Phone from "@lucide/svelte/icons/phone";
  import UserRound from "@lucide/svelte/icons/user-round";

  let { liens, contact = $bindable() }: { liens: { code: string; libelle: string }[]; contact: ContactSaisi } = $props();
</script>

<div class="deux contact-saisi">
  <label class="champ">
    <span class="etiquette">Lien</span>
    <span class="saisie"><Heart size={18} />
      <select id="contact-lien" bind:value={contact.lien}>{#each liens as l (l.code)}<option value={l.code}>{l.libelle}</option>{/each}</select>
    </span>
  </label>
  <label class="champ">
    <span class="etiquette">Téléphone <span class="facultatif">facultatif</span></span>
    <span class="saisie"><Phone size={18} /><input id="contact-telephone" bind:value={contact.telephone} inputmode="tel" autocomplete="off" placeholder="622 00 00 00" /></span>
  </label>
  <label class="champ">
    <span class="etiquette">Nom</span>
    <span class="saisie"><UserRound size={18} /><input id="contact-nom" bind:value={contact.nom} autocomplete="off" placeholder="BAH" /></span>
  </label>
  <label class="champ">
    <span class="etiquette">Prénom</span>
    <span class="saisie"><input id="contact-prenom" bind:value={contact.prenom} autocomplete="off" placeholder="Mariama" /></span>
  </label>
</div>
