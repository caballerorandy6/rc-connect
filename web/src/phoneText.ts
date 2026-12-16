/** Un número de Estados Unidos en grupos que se pueden dictar; los demás, como vienen. */
export const phoneText = (phone: string) => phone.replace(/^\+1(\d{3})(\d{3})(\d{4})$/, "+1 $1 $2 $3");
