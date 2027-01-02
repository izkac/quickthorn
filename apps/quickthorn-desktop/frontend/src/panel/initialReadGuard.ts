/** A hidden initial listing must not supply unseen rows to file/selection keys. */
export function guardInitialReadDispatch(
  reading: () => boolean,
  explain: (message: string) => void,
  next: (id: string) => Promise<boolean>,
): (id: string) => Promise<boolean> {
  const capturedReading = reading();
  return async id => {
    const usesEntry = /^(file|cursor|select)\./.test(id)
      || id === "nav.enter" || id === "nav.open_in_other_pane" || id === "nav.open_in_new_tab";
    if ((capturedReading || reading()) && usesEntry) {
      explain("Reading folder… Wait for the list, or cancel reading.");
      return true;
    }
    return next(id);
  };
}
