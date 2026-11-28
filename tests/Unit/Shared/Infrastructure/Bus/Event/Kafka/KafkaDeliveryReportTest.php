<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Event\Kafka;

use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaDeliveryReport;
use App\Tests\Unit\UnitTestCase;

final class KafkaDeliveryReportTest extends UnitTestCase
{
    public function testStartsWithoutAFailure(): void
    {
        self::assertNull((new KafkaDeliveryReport())->failure());
    }

    public function testKeepsTheReasonOfAFailedDelivery(): void
    {
        $report = new KafkaDeliveryReport();

        $report->record(RD_KAFKA_RESP_ERR__TIMED_OUT, 'Local: Timed out');

        self::assertSame('Local: Timed out', $report->failure());
    }

    public function testNamesAFailureThatCarriesNoMessage(): void
    {
        $report = new KafkaDeliveryReport();

        $report->record(RD_KAFKA_RESP_ERR__TIMED_OUT, null);

        self::assertSame('unknown error', $report->failure());
    }

    public function testIgnoresASuccessfulDelivery(): void
    {
        $report = new KafkaDeliveryReport();

        $report->record(RD_KAFKA_RESP_ERR_NO_ERROR, null);

        self::assertNull($report->failure());
    }

    public function testResetForgetsTheFailure(): void
    {
        $report = new KafkaDeliveryReport();
        $report->record(RD_KAFKA_RESP_ERR__TIMED_OUT, 'Local: Timed out');

        $report->reset();

        self::assertNull($report->failure());
    }

    public function testKeepsAFatalErrorForTheLifeOfTheProcess(): void
    {
        $report = new KafkaDeliveryReport();

        $report->recordError(RD_KAFKA_RESP_ERR__FATAL, 'Fatal: sequence gap');
        $report->reset();

        self::assertSame('Fatal: sequence gap', $report->fatalError());
    }

    public function testAFatalDeliveryFailureIsAFatalError(): void
    {
        $report = new KafkaDeliveryReport();

        $report->record(RD_KAFKA_RESP_ERR__FATAL, 'Fatal: sequence gap');

        self::assertSame('Fatal: sequence gap', $report->fatalError());
    }

    public function testOtherErrorsAreNotFatal(): void
    {
        $report = new KafkaDeliveryReport();

        $report->recordError(RD_KAFKA_RESP_ERR__TRANSPORT, 'broker down');
        $report->record(RD_KAFKA_RESP_ERR__TIMED_OUT, 'Local: Timed out');

        self::assertNull($report->fatalError());
    }
}
