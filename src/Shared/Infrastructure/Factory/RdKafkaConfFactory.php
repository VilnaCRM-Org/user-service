<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Factory;

use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaDeliveryReport;
use RdKafka\Conf;
use RdKafka\Message;
use RdKafka\TopicConf;

/**
 * Builds the producer configuration of the company Kafka bus.
 *
 * Idempotence and acks=all are what notification-service's producer contract
 * demands: a retried send never writes a duplicate record and an acknowledged
 * record survives the loss of a broker.
 */
final readonly class RdKafkaConfFactory
{
    public function __construct(
        private string $bootstrapServers,
        private string $clientId,
        private string $securityProtocol,
        private string $saslMechanism,
        private string $saslUsername,
        private string $saslPassword,
        private int $deliveryTimeoutMs
    ) {
    }

    public function create(KafkaDeliveryReport $deliveryReport): Conf
    {
        return $this->configure(new Conf(), $deliveryReport);
    }

    /**
     * Applies the producer settings to the given Conf, so that the settings
     * and the callbacks can be observed on a recording Conf.
     */
    public function configure(Conf $conf, KafkaDeliveryReport $deliveryReport): Conf
    {
        $conf->set('metadata.broker.list', $this->bootstrapServers);
        $conf->set('client.id', $this->clientId);
        $conf->set('security.protocol', $this->securityProtocol);
        $conf->set('enable.idempotence', 'true');

        if (str_starts_with(strtolower(trim($this->securityProtocol)), 'sasl_')) {
            $conf->set('sasl.mechanisms', $this->saslMechanism);
            $conf->set('sasl.username', $this->saslUsername);
            $conf->set('sasl.password', $this->saslPassword);
        }

        $this->reportTo($conf, $deliveryReport);

        return $conf;
    }

    /**
     * The topic-level settings: the global Conf::dump() does not list them,
     * so they live on a TopicConf that the producer passes to newTopic().
     */
    public function createTopicConf(): TopicConf
    {
        return $this->configureTopic(new TopicConf());
    }

    /**
     * request.required.acks defaults to -1 in librdkafka, so only a recording
     * TopicConf can prove that the setting is written explicitly.
     */
    public function configureTopic(TopicConf $topicConf): TopicConf
    {
        $topicConf->set('request.required.acks', '-1');
        $topicConf->set('message.timeout.ms', (string) $this->deliveryTimeoutMs);

        return $topicConf;
    }

    private function reportTo(Conf $conf, KafkaDeliveryReport $deliveryReport): void
    {
        $conf->setDrMsgCb(
            static function (mixed $producer, Message $message) use ($deliveryReport): void {
                $deliveryReport->record($message->err, $message->errstr());
            }
        );

        $conf->setErrorCb(
            static function (mixed $producer, int $error, string $reason) use (
                $deliveryReport
            ): void {
                $deliveryReport->recordError($error, $reason);
            }
        );
    }
}
