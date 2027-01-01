Берём следующий элемент и сдвигаем всё, что больше него, вправо.

## Шаги для `5 2 4 6`

<table class="arr"><tr><td class="seen">5</td><td class="key">2</td><td>4</td><td>6</td></tr></table>
<table class="arr"><tr><td class="seen">2</td><td class="seen">5</td><td class="key">4</td><td>6</td></tr></table>
<table class="arr"><tr><td class="seen">2</td><td class="seen">4</td><td class="seen">5</td><td class="key">6</td></tr></table>

## Код

```js
function insertionSort(a) {
    for (let j = 1; j < a.length; j++) {
        const key = a[j]
        let i = j - 1
        while (i >= 0 && a[i] > key) a[i + 1] = a[i--]
        a[i + 1] = key
    }
    return a
}
```

> [!note] Инвариант
> Перед каждым шагом часть слева от `j` уже отсортирована.

Сложность: $O(n^2)$, на почти отсортированных данных $O(n)$.
