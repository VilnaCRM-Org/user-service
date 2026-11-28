<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Factory;

use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaDeliveryReport;
use App\Shared\Infrastructure\Factory\RdKafkaConfFactory;
use App\Tests\Unit\UnitTestCase;
use RdKafka\Producer;

final class RdKafkaConfFactoryTest extends UnitTestCase
{
    public function testConfiguresAnIdempotentProducerThatWaitsForAllReplicas(): void
    {
        $settings = $this->factory('plaintext')->create(new KafkaDeliveryReport())->dump();

        self::assertSame('kafka:9092', $settings['bootstrap.servers']);
        self::assertSame('user-service', $settings['client.id']);
        self::assertSame('plaintext', $settings['security.protocol']);
        self::assertSame('true', $settings['enable.idempotence']);
        self::assertSame('-1', $settings['request.required.acks']);
        self::assertSame('5000', $settings['message.timeout.ms']);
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

    public function testReportsAFailedDeliveryToTheDeliveryReport(): void
    {
        if (!extension_loaded('rdkafka')) {
            self::markTestSkipped('The delivery callback needs the real ext-rdkafka.');
        }

        $report = new KafkaDeliveryReport();
        $producer = new Producer($this->factory('plaintext', 'localhost:1', 500)->create($report));

        $producer->newTopic('notifications')->produce(RD_KAFKA_PARTITION_UA, 0, 'payload');
        $producer->flush(5000);

        self::assertNotNull($report->failure());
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
