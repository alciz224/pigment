<script lang="ts">
  // Quelques lignes à écrire : la zone grandit avec le texte ; près de la limite, on dit ce qui reste.
  let {
    etiquette,
    aide = "",
    longueur,
    value = $bindable(""),
  }: { etiquette: string; aide?: string | null; longueur: number; value?: string } = $props();
  const id = $props.id();
  const reste = $derived(longueur - value.length);
  const dit = $derived(reste <= 200 ? `Encore ${reste} ${reste > 1 ? "lettres" : "lettre"}.` : aide);
</script>

<div class="champ">
  <label for={id}>{etiquette}</label>
  <span class="saisie zone"><textarea {id} bind:value rows="4" maxlength={longueur} aria-describedby={dit ? `${id}-aide` : undefined}></textarea></span>
  {#if dit}<span class="aide" id="{id}-aide">{dit}</span>{/if}
</div>
