<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Factory;

use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaDeliveryReport;
use App\Shared\Infrastructure\Factory\RdKafkaConfFactory;
use App\Tests\Unit\UnitTestCase;
use RdKafka\Conf;
use RdKafka\Message;
use RdKafka\TopicConf;

final class RdKafkaConfFactoryTest extends UnitTestCase
{
    public function testConfiguresAnIdempotentProducer(): void
    {
        $settings = $this->factory('plaintext')->create(new KafkaDeliveryReport())->dump();

        // dump() reports canonical librdkafka names: `bootstrap.servers` is an alias
        // of `metadata.broker.list`.
        self::assertSame('kafka:9092', $settings['metadata.broker.list']);
        self::assertSame('user-service', $settings['client.id']);
        self::assertSame('plaintext', $settings['security.protocol']);
        self::assertSame('true', $settings['enable.idempotence']);
    }

    public function testTopicSettingsWaitForAllReplicasAndBoundTheDelivery(): void
    {
        $settings = $this->factory('plaintext')->createTopicConf()->dump();

        self::assertSame('-1', $settings['request.required.acks']);
        self::assertSame('5000', $settings['message.timeout.ms']);
    }

    public function testTopicConfWritesTheAcknowledgementSettingExplicitly(): void
    {
        $topicConf = new class () extends TopicConf {
            /** @var array<string, string> */
            public array $written = [];

            public function set(string $name, string $value): void
            {
                $this->written[$name] = $value;
                parent::set($name, $value);
            }
        };

        $this->factory('plaintext')->configureTopic($topicConf);

        self::assertSame('-1', $topicConf->written['request.required.acks']);
        self::assertSame('5000', $topicConf->written['message.timeout.ms']);
    }

    public function testRegistersTheDeliveryReportCallback(): void
    {
        $report = new KafkaDeliveryReport();
        $conf = $this->recordingConf();

        $this->factory('plaintext')->configure($conf, $report);

        self::assertIsCallable($conf->deliveryCallback);
        $message = new class () extends Message {
            public function errstr(): string
            {
                return 'Broker: Message timed out';
            }
        };
        $message->err = RD_KAFKA_RESP_ERR__MSG_TIMED_OUT;

        ($conf->deliveryCallback)(null, $message);

        self::assertSame('Broker: Message timed out', $report->failure());
    }

    public function testRegistersTheErrorCallback(): void
    {
        $report = new KafkaDeliveryReport();
        $conf = $this->recordingConf();

        $this->factory('plaintext')->configure($conf, $report);

        self::assertIsCallable($conf->errorCallback);
        ($conf->errorCallback)(null, RD_KAFKA_RESP_ERR__FATAL, 'fenced producer');

        self::assertSame('fenced producer', $report->fatalError());
    }

    public function testPlaintextDoesNotConfigureSasl(): void
    {
        $settings = $this->factory('plaintext')->create(new KafkaDeliveryReport())->dump();

        self::assertNotSame('alice', $settings['sasl.username'] ?? '');
        self::assertSame('', $settings['sasl.password'] ?? '');
    }

    public function testSslDoesNotConfigureSasl(): void
    {
        $settings = $this->factory('ssl')->create(new KafkaDeliveryReport())->dump();

        self::assertSame('ssl', $settings['security.protocol']);
        self::assertNotSame('alice', $settings['sasl.username'] ?? '');
    }

    public function testSaslProtocolsConfigureTheCredentials(): void
    {
        foreach (['sasl_plaintext', 'sasl_ssl'] as $protocol) {
            $settings = $this->factory($protocol)
                ->create(new KafkaDeliveryReport())
                ->dump();

            self::assertSame($protocol, $settings['security.protocol']);
            self::assertSame('SCRAM-SHA-512', $settings['sasl.mechanisms']);
            self::assertSame('alice', $settings['sasl.username']);
            self::assertNotSame('', $settings['sasl.password']);
        }
    }

    private function recordingConf(): Conf
    {
        return new class () extends Conf {
            public mixed $deliveryCallback = null;
            public mixed $errorCallback = null;

            public function setDrMsgCb(callable $callback): void
            {
                $this->deliveryCallback = $callback;
            }

            public function setErrorCb(callable $callback): void
            {
                $this->errorCallback = $callback;
            }
        };
    }

    private function factory(
        string $securityProtocol,
        string $bootstrapServers = 'kafka:9092',
        int $deliveryTimeoutMs = 5000
    ): RdKafkaConfFactory {
        return new RdKafkaConfFactory(
            $bootstrapServers,
            'user-service',
            $securityProtocol,
            'SCRAM-SHA-512',
            'alice',
            'secret',
            $deliveryTimeoutMs
        );
    }
}
