# Состояния A3909 и D1301

[Полный отчёт на исходной ревизии](https://github.com/SckraT/OpenSCL4/blob/4dcd67773cbf72186db96a6601f53c6a1f9b48c6/docs/model-parity-fill-batch3.md) · [Приёмка и другие замеры](history/archive.md#parity) · [Актуальные проверки](architecture/parity.md)

В исходной матрице для A3909 фиксировали два независимых ограничения. Первое относилось к `batteryLevelLeft` на обеих поверхностях, второе к доступности `volumeAdjustments` в окне.

> Захваченное состояние A3909 не содержит левую батарею (`battery.left == None`)

> Захваченная пара A3909 сообщает earbuds как не соединённые между собой (`twsStatus: Disconnected`)

Для строки `noiseCanceling` у D1301 в исходном окне зафиксировано следующее ограничение.

> модель не подтверждает sound mode, поэтому страница не рисует control
