<script lang="ts">
  // « Rester connecté » : jamais coché d'avance dans un navigateur (poste partagé, T20). Ouvert
  // depuis l'écran du téléphone, le portail est chez la personne : coché.
  let { garder = $bindable(false) }: { garder?: boolean } = $props();
  const id = $props.id();
</script>

<label class="case" for={id}>
  <input {id} type="checkbox" bind:checked={garder} />
  <span>Rester connecté sur cet appareil<small>Seulement s'il est à vous.</small></span>
</label>
