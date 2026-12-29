<script lang="ts">
  // Les initiales d'une personne, dans l'ordre où son nom s'écrit : « BAH Aïssatou » → BA.
  let { nom, ton = "", grand = false }: { nom: string; ton?: string; grand?: boolean } = $props();
  const initiales = $derived(
    nom
      .replace(/\s*\(.*\)$/, "")
      .split(/\s+/)
      .slice(0, 2)
      .map((m) => m.charAt(0).toUpperCase())
      .join(""),
  );
</script>

<span class={[grand ? "avatar-fiche" : "avatar-eleve", ton]} aria-hidden="true">{initiales}</span>
