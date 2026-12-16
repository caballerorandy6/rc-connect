interface Openable {
  call_id: string;
  mine: boolean;
}

/** La ficha que se ve: la que estaba abierta, si sigue en la lista; si no, la primera que ya es suya, o la primera. */
export const openTask = <T extends Openable>(tasks: T[], open: string | null): T | undefined =>
  tasks.find(({ call_id }) => call_id === open) ?? tasks.find(({ mine }) => mine) ?? tasks[0];
