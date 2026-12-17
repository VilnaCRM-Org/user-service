<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Event\Kafka;

use App\Shared\Application\DTO\BusEnvelope;
use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaDeliveryReport;
use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaNotDeliveredException;
use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaNotFlushedException;
use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaProducerFatalException;
use App\Shared\Infrastructure\Bus\Event\Kafka\RdKafkaBusEnvelopePublisher;
use App\Tests\Shared\Bus\Support\BusEnvelopeEncoderFixture;
use App\Tests\Unit\UnitTestCase;
use PHPUnit\Framework\MockObject\MockObject;
use RdKafka\Exception as RdKafkaException;
use RdKafka\Producer;
use RdKafka\ProducerTopic;
use RdKafka\TopicConf;
use Symfony\Component\Messenger\Exception\StopWorkerExceptionInterface;

final class RdKafkaBusEnvelopePublisherTest extends UnitTestCase
{
    private const ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e44';
    private const USER_ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e55';
    private const SEQUENCE_GAP_MESSAGE = <<<'MESSAGE'
The Kafka producer failed fatally and the worker must restart: Fatal: sequence gap.
MESSAGE;

    private Producer&MockObject $producer;
    private ProducerTopic&MockObject $topic;
    private TopicConf&MockObject $topicConf;
    private KafkaDeliveryReport $report;
    private RdKafkaBusEnvelopePublisher $publisher;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->producer = $this->createMock(Producer::class);
        $this->topic = $this->createMock(ProducerTopic::class);
        $this->topicConf = $this->createMock(TopicConf::class);
        $this->report = new KafkaDeliveryReport();
        $this->publisher = new RdKafkaBusEnvelopePublisher(
            $this->producer,
            $this->report,
            BusEnvelopeEncoderFixture::create(),
            $this->topicConf,
            'notifications',
            5000
        );
    }

    public function testProducesTheEnvelopeKeyedByTheOwnerAndWaitsForTheBroker(): void
    {
        $envelope = $this->envelope();
        $this->producer->expects($this->once())
            ->method('newTopic')
            ->with('notifications', $this->topicConf)
            ->willReturn($this->topic);
        $this->topic->expects($this->once())
            ->method('produce')
            ->with(
                RD_KAFKA_PARTITION_UA,
                0,
                BusEnvelopeEncoderFixture::encode($envelope),
                self::USER_ID
            );
        $this->producer->expects($this->once())->method('poll')->with(0);
        $this->producer->expects($this->once())
            ->method('flush')
            ->with(7000)
            ->willReturn(RD_KAFKA_RESP_ERR_NO_ERROR);

        $this->publisher->publish($envelope);
    }

    public function testThrowsWhenTheBrokerDoesNotAcknowledgeInTime(): void
    {
        $this->producer->method('newTopic')->willReturn($this->topic);
        $this->producer->method('flush')->willReturn(RD_KAFKA_RESP_ERR__TIMED_OUT);

        $this->expectException(KafkaNotFlushedException::class);
        $this->expectExceptionMessage(
            'Kafka did not acknowledge envelope ' . self::ID . ' in time (rdkafka error -185).'
        );

        $this->publisher->publish($this->envelope());
    }

    public function testThrowsWhenTheBrokerRefusesTheRecord(): void
    {
        $this->producer->method('newTopic')->willReturn($this->topic);
        $this->producer->method('flush')->willReturnCallback(
            function (): int {
                $this->report->record(RD_KAFKA_RESP_ERR__TIMED_OUT, 'Local: Message timed out');

                return RD_KAFKA_RESP_ERR_NO_ERROR;
            }
        );

        $this->expectException(KafkaNotDeliveredException::class);
        $this->expectExceptionMessage(
            'Kafka refused envelope ' . self::ID . ': Local: Message timed out.'
        );

        $this->publisher->publish($this->envelope());
    }

    public function testAFatalProducerErrorStopsTheWorker(): void
    {
        $this->producer->method('newTopic')->willReturn($this->topic);
        $this->producer->method('flush')->willReturnCallback(
            function (): int {
                $this->report->recordError(RD_KAFKA_RESP_ERR__FATAL, 'Fatal: sequence gap');

                return RD_KAFKA_RESP_ERR__TIMED_OUT;
            }
        );

        $this->expectException(KafkaProducerFatalException::class);
        $this->expectExceptionMessage(
            'The Kafka producer failed fatally and the worker must restart: Fatal: sequence gap.'
        );

        $this->publisher->publish($this->envelope());
    }

    public function testAFatalErrorThrownByProduceStopsTheWorker(): void
    {
        $this->producer->method('newTopic')->willReturn($this->topic);
        $thrown = new RdKafkaException('Fatal: sequence gap', RD_KAFKA_RESP_ERR__FATAL);
        $this->topic->method('produce')->willThrowException($thrown);
        $this->producer->expects($this->never())->method('flush');

        try {
            $this->publisher->publish($this->envelope());
            self::fail('The publisher must stop the worker.');
        } catch (KafkaProducerFatalException $exception) {
            self::assertSame(self::SEQUENCE_GAP_MESSAGE, $exception->getMessage());
            self::assertSame($thrown, $exception->getPrevious());
        }
    }

    public function testAnotherProduceErrorIsRethrownUnchangedForRetry(): void
    {
        $this->producer->method('newTopic')->willReturn($this->topic);
        $thrown = new RdKafkaException('Local: Queue full', RD_KAFKA_RESP_ERR__QUEUE_FULL);
        $this->topic->method('produce')->willThrowException($thrown);
        $this->producer->expects($this->never())->method('flush');

        try {
            $this->publisher->publish($this->envelope());
            self::fail('The publisher must rethrow the produce error.');
        } catch (RdKafkaException $exception) {
            self::assertSame($thrown, $exception);
        }
    }

    public function testAProducerThatFailedFatallyEarlierProducesNothing(): void
    {
        $this->report->recordError(RD_KAFKA_RESP_ERR__FATAL, 'Fatal: sequence gap');
        $this->producer->expects($this->never())->method('newTopic');

        try {
            $this->publisher->publish($this->envelope());
            self::fail('The publisher must refuse to produce.');
        } catch (StopWorkerExceptionInterface) {
            $this->addToAssertionCount(1);
        }
    }

    public function testForgetsTheFailureOfThePreviousRecord(): void
    {
        $this->report->record(RD_KAFKA_RESP_ERR__TIMED_OUT, 'Local: Message timed out');
        $this->producer->method('newTopic')->willReturn($this->topic);
        $this->producer->method('flush')->willReturn(RD_KAFKA_RESP_ERR_NO_ERROR);

        $this->publisher->publish($this->envelope());

        self::assertNull($this->report->failure());
    }

    private function envelope(): BusEnvelope
    {
        return new BusEnvelope(
            self::ID,
            'user.account.password_changed',
            '2026-11-28T10:15:30Z',
            ['code' => 'password_changed'],
            self::USER_ID
        );
    }
}
